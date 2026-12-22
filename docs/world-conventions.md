# World coordinates, time and asset conventions

[Design](design.md#coordinates-and-contact) · [Code audit and tests](world-audit.md) · [Migration order](roadmap.md#large-world-migration)

Use these contracts for new large-world interfaces. Existing rules, tools
and formats keep their published behavior. A change to the meaning of a
number requires a versioned transition. See the audit for the limits in
force today.

## Spaces and units

A neutral actor and a camera look down −Z in a right-handed world. +X is
right and +Y is up. X × Y = Z. Use meters, seconds, kilograms, radians,
m/s and m/s² at interchange boundaries. Label exceptions such as
`fov_degrees`, `height_cm`, grid units and ticks. Simulation time advances
in fixed steps of 1/60 s. Convert authored frame rates as rational numbers
and define which sample owns a contact at a boundary.

| Boundary | Representation | Permitted operation |
| --- | --- | --- |
| Confirmed state, rules, replay | Integer position, offset, rate and tick types | Apply checked, versioned transitions. Only confirmed inputs and recorded decisions affect state. |
| Authoring and import | Source metadata, integer placement and binary64 local transforms | Evaluate the hierarchy, preview quantization and cook the authoritative values once. Preserve the originals for export. |
| Rendering | An independent per-view integer origin and bounded binary32 relative data | Derive each draw from snapshots. Never write camera rounding or render timing into simulation. |

Use distinct types for a position, a displacement, a direction, a velocity,
a cell key and an index into a resident buffer. Distinguish asset, joint,
instance, simulation-local, world, view and clip spaces. A subtraction
of two world positions yields a displacement. A point plus a displacement
requires a range check. A transform declares both spaces. Keep absolute
ticks, durations, local steps, presentation time and frame numbers distinct.

### Addressing and precision

One grid unit is 1/4096 m. Per axis, a region spans 64 m or 262144 units.
Use a signed `i32` region and a `u32` local in `[0, 262144)`. With a positive
divisor, split a checked `i64` absolute coordinate by Euclidean division
and reconstruct after widening the region. Reject a noncanonical stored
pair. Normalize deliberate movement in wide arithmetic before narrowing.

| Absolute units | Region | Local |
| ---: | ---: | ---: |
| −2⁴⁹ | −2147483648 | 0 |
| −262145 | −2 | 262143 |
| −262144 | −1 | 0 |
| −1 | −1 | 262143 |
| 0 | 0 | 0 |
| 262144 | 1 | 0 |
| 2⁴⁹ − 1 | 2147483647 | 262143 |

The address interval is `[-2^49, 2^49)` in units or `[-2^37, 2^37)` in
meters on each axis. Reject −2⁴⁹ − 1 and +2⁴⁹. A body's shape, swept extent,
lookahead and intermediate calculations may impose much smaller limits.
Publish each limit separately from the tested workload.

* Two valid positions differ by at most 2⁵⁰ − 1 per axis. Widen **before**
  subtracting narrower inputs. A three-axis squared length is bounded by
  3(2⁵⁰ − 1)², which needs 102 unsigned bits. Use `u128` for a squared
  distance or `i128` for a sum of signed products. Re-evaluate bounds for
  further products, determinants, scaling and accumulated sums.
* If every absolute difference is at most 2³⁰ units, the same sum is at
  most 3 × 2⁶⁰ and fits in `i64`. Reject distant candidates by component
  before squaring for bounded reach tests. Clipping a distance above a
  cutoff can preserve membership yet destroy a nearest-neighbor ordering.
* Use explicit checked operations or a documented bound including the
  sign and rounding step. Fail an invalid transaction before publication.
  Reserve saturation for named limits or proven cutoff tests and
  modular arithmetic for specified counters or random functions. An overflow never wraps a world.
* Round a new authored position to the nearest grid unit, ties away from
  zero. Validate finite inputs and the rounded wide result **before** a
  narrowing cast. Grid addressing always floors. Existing snap, sweep,
  interpolation and division rules keep their own tie conventions.
  For new integer ratios specify numerator width, denominator sign,
  quotient rounding and remainder storage. Never infer these from a cast.

### Bounded simulations

Pin a world anchor (checked `i64` XYZ) and a `u64` start tick for the life of
a local simulation. A point maps by subtracting the anchor in world units,
checking the local model's domain and narrowing once. Invert with checked
addition and validate the world result. Apply the same checks to volume
edges and all neighbors needed for a step. An XZ model needs an explicit
height rule and a cell size. Preserve its authored terrain, random seed
space and origin. A different global placement alone never reseeds it.

A local clock may advance conditionally. Record its epoch and advances or
freeze intervals so that a paused encounter can resume exactly. Only an
uninterrupted, unit-rate segment uses `world_tick = start_tick + local_tick`.
At the last valid boundary either transfer ownership atomically or reject
the proposed step with a stable reason. Include the old and new anchors,
effective tick, generation, contacts, pending work and persistent IDs in a
handoff. Validate the destination before releasing the old owner. Retrying
the transfer must reproduce one result. A view shift never triggers this
operation.

The coordinate grid only encodes location. Physics islands, broad-phase
cells, navigation tiles, asset pages, activation areas, durable chunks
and network interest sets may all have different extents, keys and
lifetimes. Specify their own half-open bounds, border queries and revision
rules. Only one owner writes an entity. References across a seam are
read-only. Use confirmed activity and position to wake AI. A camera,
a cache miss or a page eviction cannot suspend collision or advance time.

## Time and reproducibility

The long-running authority uses a checked `u64` tick. Input I[t] advances
S[t] to S[t+1] and emits E[t]. State the clock and whether a reported value
is an input tick or a resulting boundary. Use half-open windows. Stop or
perform a versioned epoch transition before exhaustion. Reject an
unrepresentable delay, subtraction before the epoch or stale generation.
Presentation can interpolate, pause or drop frames without changing steps.

At 60 Hz, one position unit per tick is 0.0146484375 m/s. One unit per
tick² is 0.87890625 m/s². Choose velocity and acceleration precision
independently of the position grid. For slow movement retain additional
fraction bits or carry a bounded integer remainder. For example, advancing
one unit every three ticks can accumulate one third per step, emit the
Euclidean quotient and retain the remainder in [0, 3). Preserve that
remainder through save, correction, transfer and replay, including on
reversal. Define reset behavior at collisions. For authored root motion,
quantize cumulative displacements from a fixed origin and difference
adjacent results. This preserves the endpoint of the quantized clip.

* Specify the random algorithm, stream key, seed, tick or phase encoding,
  draw ordinal and consumption on each branch per ruleset. Partition work
  by stable IDs. Keep legacy low-width mixing intact. A new long-running
  stream must include the high tick bits in its input. Never derive draws from
  worker IDs, map iteration or frame rate.
* Sort requests and tie breaks by documented stable keys. Pin revisions,
  logical quotas and application ticks. On a late worker, perform the same
  work locally or stall that logical tick. On logical exhaustion use the
  ruleset's continuation or failure. Apply the [navigation rules](engine-targets.md#shared-simulation)
  to path work. Record externally selected availability decisions before
  applying them. Playback cannot depend on disk or thread completion order.
* Separate persistent entity IDs, generation-checked runtime handles,
  operation IDs and prediction IDs. Map a provisional creation to one
  confirmed ID on acceptance. Remove it on rejection. Reject stale messages
  after reuse and retire exhausted generations. Persist retry watermarks
  and the mapping needed to reconcile in-flight operations.

### Formats and compatibility

Version rules, wire protocol, save schema, replay schema and cooked content
independently. Record the compatible versions and identities of the exact
simulation dependencies in new histories. A content update never silently
changes an old replay. Pin a supported reader and rule implementation or
reject before mutation. Converters write a new artifact and retain the
original. Check the first differing input, decision, event and boundary.

For new binary records specify field order, widths, signedness, byte order
(little-endian by default), collection limits, stable sort keys, absence
markers and exact digest input. Exclude padding and machine-sized fields.
For new JSON interfaces encode integers beyond the consumer's exact range
as canonical decimal strings under a declared schema. Preserve all
existing encodings, including old JSON numbers, hashes and lane order.
Asset identity and replay identity have separate purposes. Follow
[Virtual Assets](virtual-assets.md) for BLAKE3-256 content keys, including
dependencies. Existing source checks and trace algorithms keep their IDs.

## Transforms and content

Try [the evaluated rig](../tools/assets/SPACE.md) to exercise a subset
of these rules with the asset CLI and optional Blender readback.

Use active right-handed rotations. Positive π/2 about +Y maps −Z to −X.
Write matrices acting on column vectors. Local TRS is `T × R × S` and
`world = parent × local`. A point has homogeneous w = 1, a vector w = 0.
Store new interchange matrices column by column with translation in the
last column. Declare GPU packing and multiplication explicitly. Test with
an asymmetric rotation and translation. An API storage transpose is
separate from changing bases.

Store unit quaternions as (x, y, z, w), scalar last, Hamilton product.
`q_parent * q_local` applies the local rotation first. Reject nonfinite and
zero-length rotations. Normalize during cook. For a standalone pose choose
the sign with the first nonzero of (w, x, y, z) positive. For animation
preserve the source interpolation and track continuity, including the
corresponding tangents when changing key signs. Preserve authored turns by
sampling the complete track before shortest-arc display interpolation.
Floating skinning never supplies authoritative contact data.

| Source | Import decision |
| --- | --- |
| [Maya settings](https://help.autodesk.com/cloudhelp/2026/ENU/Maya-Customizing/files/GUID-4D653DC9-57AA-4D8B-987A-5B7A9735CAF0.htm) | Read the actual up axis, distance unit and time unit. For default Y-up centimeters multiply distances by 0.01. Evaluate [transform order and pivots](https://help.autodesk.com/cloudhelp/2026/ENU/Maya-Tech-Docs/CommandsPython/xform.html), including joint orientation, before adapting the matrix convention. |
| [Blender axes](https://docs.blender.org/manual/en/5.0/files/import_export/obj.html) | For the +Y-forward, Z-up authoring convention use (x, z, −y). Record [unit settings](https://docs.blender.org/manual/en/latest/scene_layout/scene/properties.html) and exporter conversion. Skip an axis or unit conversion already baked by export. |
| [glTF 2.0 and GLB](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html) | Retain the right-handed Y-up meter basis. Asset front is +Z and a camera looks down −Z. If a neutral actor needs facing correction, rotate its actor mount once by π about Y. Preserve scene placements, camera frames and child-local transforms. |
| [USD stage axes](https://openusd.org/release/api/group___usd_geom_up_axis__group.html) and [linear units](https://openusd.org/release/api/group___usd_geom_linear_units__group.html) | Resolve Y or Z up and the effective `metersPerUnit` on the composed stage. Record authored values and fallback decisions, including the site up axis and default 0.01 m per unit. Respect assembly corrections. Interpret evaluated distances instead of scaling each raw translation independently. |

1. Store source axis signs, unit scale, time base, handedness, facing,
   pivot, rotation order, layer or export settings, effective conversion
   and tool versions in a versioned asset description. Require an explicit
   convention when ambiguous. Include settings that affect output in the
   cook key. Keep the UUID on reimport. Preserve the source and reversible
   edit metadata separately from the baked products.
2. For an invertible basis and unit conversion C, map a point by C and a
   transform between two converted spaces by `C × M × inverse(C)`. For
   different endpoints use the destination conversion on the left and
   inverse source conversion on the right. Apply the rule to joints,
   inverse binds, morph deltas, animation and sockets. Test the skin in
   bind pose and in motion. Convert root motion, collision, navigation and
   per-tick attack paths from the same evaluated hierarchy.
3. Under linear transform A, transform a normal by inverse transpose and
   renormalize. Transform tangents by A and orthogonalize against the
   normal. Apply the parity of the **net** transform to winding and tangent
   handedness once. Track mirrored instances at draw time if still live.
   Bake supported static nonuniform scale or shear into geometry and its
   collision product. For deforming hierarchies preserve a supported affine
   transform or reject with the node name. Reject singular conversions.
   Never silently drop a pivot or approximate shear as a rigid rotation.
4. New surface inputs use upper-left UV origin, +U right, +V down and
   tangent-space +Y along the bitangent. Reconstruct
   `B = sign × cross(N, T)`. Track UV reflection and normal-map channel
   convention independently. Test with a directional bump and mirrored UVs.
   Respect supplied tangents. Compare generated bases, including MikkTSpace,
   against the authored bake before committing to a generator.
5. Decode color textures using the declared transfer function. Use linear
   values for alpha, normal, occlusion, roughness and metallic channels.
   Record channel packing, roughness convention, alpha mode, cutoff, sidedness
   and material version. New physically calibrated lights declare directional
   illuminance in lux, point or spot intensity in candela with the angular
   distribution, or emitter luminance in cd/m². Label artistic gains
   separately. Do not reinterpret old sample intensities as measurements.

## Views, sound and rendering

A relative frame starts with an integer origin O and a small residual eye
offset. For a world position P compute `P − O` in integers, convert that
bounded difference to meters, then apply the residual and interpolated
local motion. Never convert P and O separately to binary32. At 4096 m one
grid unit is 2⁻¹² m. Binary32 represents every integer grid point through
±2²⁴ units, but 2²⁴ + 1 already rounds. Sub-grid interpolation, long
transforms and projection may require a closer origin. A binary64 working
value preserves individual grid points across the address range. Retain
integer placement plus local detail for high-precision authoring.

* Choose an origin and error budget for each main view, remote camera,
  mirror view, light and GI volume. Pass checked relative transforms between
  them. Snap shadow coverage and probe grids against stable world cells.
  Sample wind, foliage, water and procedural noise using anchored cells and
  local phase. Reduce periodic integer time before conversion. For aperiodic
  updates use bounded deltas and explicit epochs. Keep a shared particle
  simulation in its own frame, then transform it per view.
* Animate in skeleton space, attach to the relative instance, and retain the
  prior rendered pose. Compute emitter-to-listener vectors before floating
  conversion for every audio listener. A coordinate shift creates neither
  Doppler motion nor a new event. Use physical relative velocities for
  motion and audio.
* Use top-left pixel coordinates, +Y down, pixel centers at half integers.
  The [D3D12 clip range](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_rasterizer_desc)
  is 0 ≤ z ≤ w with depth clipping. The forest baseline uses forward depth,
  clear 1 and less-or-equal. Declare near/far, compare, bias sign, shadow
  test, depth reconstruction and pyramid reduction per projection. For
  conservative farthest-depth occlusion use max under forward depth, min
  under reversed depth. Test uncovered samples, grazing geometry and
  mirror winding. Compare reversed depth and infinite far planes separately.
* Separate internal render size from output size. Record the working
  primaries, linear HDR values, exposure and output transform. Tone-map
  once and composite the UI at output resolution under the declared
  display transfer. New temporal interfaces use jitter in internal pixels
  and motion as previous minus current unjittered normalized screen UV.
  Convert explicitly for consumers expecting pixel units.
* Retain each view's last rendered origin, residual, projection, pose, wind
  and exposure. Evaluate previous positions against the previous origin.
  A static view across a pure origin shift has zero motion. Preserve valid
  history through representable shifts. Reset invalid regions or the view
  on disocclusion, cut, seek, lost resources or incompatible frame changes.
  Follow the [temporal tests](windows-renderer.md#hdr-and-temporal-history).

[Large-world rendering alternatives](https://dev.epicgames.com/documentation/unreal-engine/large-world-coordinates-rendering-in-unreal-engine-5)
include split floats and tile plus offset representations. Start with
integer origins and bounded local data to share confirmed inputs with
headless hosts. Where this loses precision, compare a finer origin,
a split representation and higher precision using the same route. Record
pixel error, CPU and GPU time, upload bytes and authoring cost before
changing the representation.
