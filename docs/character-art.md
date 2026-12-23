# Character art

Keep the scene authoring tool, editable models and game data separate.
The Rust authoring tool describes original meshes. A Blender bridge
creates named local parts, materials and bend weights, supports editing,
and exports triangulated corners. The Rust packer validates those
corners before producing compact assets. Only the native rendering
client embeds them. Models are presentation data. They cannot supply
commands, collision geometry, damage, movement or save state.

## Inspect and rebuild

Build the Rust binaries from the repository root. The character study
uses the player renderer, materials, shadows and joint paths. It writes
a local lineup, close view, stride and action frame plus the cameras,
pixel hashes, triangle counts and allocated buffer sizes in `study.json`.

```sh
cargo build --locked --release --manifest-path viewer/Cargo.toml \
    --no-default-features --bin taktvale-3d --bin taktvale-art
taktvale-art inspect viewer/art/warden.tvr
taktvale-3d study warden my-study
taktvale-art inspect viewer/art/bellback.tvr
taktvale-3d study bellback guardian-study
taktvale-art inspect viewer/art/crossing.tvr
taktvale-art inspect viewer/art/emberford.tvr
```

Use the binaries in the release directory. For an art rebuild, choose
new paths in a local scratch directory. The example assumes that the
release directory and Blender are on the command path.

```sh
taktvale-art draft warden scratch/warden.json
blender --background --factory-startup --disable-autoexec \
    --python-exit-code 1 --python tools/art/atelier.py -- \
    scratch/warden.json scratch/warden.blend scratch/warden.parts
taktvale-art pack scratch/warden.parts scratch/warden.tvr
```

The editable scene holds one source object per unique part. A single
limb supplies both sides at runtime. Keep the `tv_part` object property,
the local pivot and the metric scale. Edit mesh vertices in object
space. Object transforms in the preview only place the parts for the
artist. The bridge exports evaluated meshes with modifiers. Set
`tv_colour` to six hex digits and use material properties `tv_kind`
and `tv_slot` for the shader and palette. Slot zero preserves the
authored colour. Slots one through three multiply it by a character
tint. The optional point attribute `tv_bend` ranges from zero to one.
Run the bridge with just an output path to export an edited local copy.

```sh
blender --background --factory-startup --disable-autoexec scratch/edited.blend \
    --python-exit-code 1 --python tools/art/atelier.py -- scratch/edited.parts
taktvale-art pack scratch/edited.parts scratch/edited.tvr
```

Review the part list and hash. To test an edit in a development branch,
replace the corresponding file under `viewer/art/`, rebuild the player
and repeat the study and encounter captures. Update the Rust draft to
preserve the source of changes intended for distribution. The packaged
game needs neither the draft nor Blender. The tools only read trusted
local projects.

## GPU animation

The viewer builds a reusable vertex and index table from the asset.
Each frame sends transforms, palette colours, bend displacements and
a map of 128-corner workgroups. A compute pass expands the requested
character parts after the effects in a shared vertex buffer. The
colour, sun shadow, depth and indirect light passes see the same posed
geometry. Only the live range feeds the light volume, even after a
larger previous frame. The benchmark reports the high-water buffer
allocations separately from the static mesh page budget.

The warden uses 18 placements from 12 source parts. Feet follow the
walk cycle and knees bend with stance height. Arms reach for the weapon
and the grip retains its length while the edge reaches the active
contact centre. The cape, feathers and tassels follow pose and replay
time through weighted offsets. The silhouette can cross the collision
capsule. Use the contact view to inspect the actual gameplay volumes.
The [lake court](bellback-dynamics.md) can also drive these parts
from a separate compound asset, including a suspended mantle with
hem collisions. This binding is specific to the Warden rig.

The original model comes from the [draft](../viewer/src/art/warden.rs).
The first checked export used Blender 5.3.1. Reopening the editable file
and exporting it again gave the same packed bytes. Windows and Linux
also packed the same corner file identically. The crested hat, triple
plume and embroidered mantle share the original attachment points.
The current warden has 18,412 unique vertices, 26,014 triangles and
451,072 bytes. A fully placed warden uses 30,122 triangles including
the second set of limbs.
Different DCC versions can change triangulation or normals. Compare
the compiled file on both machines when testing rendering.

## Bellback

Use `taktvale-art draft bellback scratch/bellback.json` to create the
[guardian](../viewer/src/art/bellback.rs). Use the same Blender bridge
and packer as for the warden. The source asset has 11 unique parts,
43,739 vertices and 66,446 triangles. The packed file occupies 1,098,864
bytes. Its digest starts with `ef421ff5d4a097f5`. The deployed guardian
uses 107,398 triangles across the original 29 placements. The flared
mane moves with the cheeks, the beard follows the jaw and the smaller
bells follow the orientation of the main bell. The studio views cover
a three-quarter view, a close view of the mask, the moving rear legs
and the raised front claws.

Six articulated legs alternate between two tripods during approach.
The shell, bell, standards and articulated head follow the encounter.
The crown position comes from the same sphere as the combat rules.
Antlers, flags and whiskers don't extend the hit volume. The eye lights
follow the head as it turns. Cloth movement and the jaw are procedural
and use the display tick. No model data is sent to other players.
The studio uses four fixed examples for inspecting changes. Use an
encounter capture for the state of a particular attack.

## Emberford

The native expedition player uses the [courier kit](../viewer/art/emberford.tvr)
on the trail. Run `taktvale-art draft emberford scratch/emberford.json`
and follow the Blender and pack steps above with the same basename.
The [draft](../viewer/src/art/emberford.rs) faces negative Z. The kit has
12 parts, 13,205 unique vertices and 19,442 triangles across all four
crests. The packed file occupies 328,328 bytes. A traveler also uses the
warden's tunic, mantle and articulated limbs.

The fox ears, hare ears, antlers and butterfly wings each use a mirrored
pair of the same part. The face, eyes, hat, chimes, satchel, lantern
and mallet have separate pivots. The pack includes a sheathed blade. The
[trail scene](../viewer/bellback/examples/trail.json) exercises the
attachments during travel and camp work. Use the [expedition
player](bellback-stage.md#follow-the-travelers) for captures. Entering
the court selects the battle rig.

## Timber Crossing

Run `taktvale-art draft crossing scratch/crossing.json` and use the Blender
and pack commands above with the same basename. The [draft](../viewer/src/art/timber.rs)
includes one shared face, coat and boot, four hats, and a fox with
independent ears and tail. The packed [model](../viewer/art/crossing.tvr)
contains 12 parts, 20,078 vertices and 30,204 triangles, including all
hat variants. It occupies 502,868 bytes.

In the local frame, positive Z points forward. Slots 1, 2 and 3 tint
the coat, hair and skin. The stage converts the packed pigments and
seat colours to linear values for its plain pass. The four seats wear
the ranger hat, cap, straw hat and hood in order. Keep the face clear
of the animated eyes, brows and mouth. Those features, arms, legs,
hands, tools and carried logs are generated from the live pose. Their
geometry is absent from the rest parts in the workshop.

The scene keeps one GPU copy of the packed parts. Each frame supplies
25 placements for four workers and a fox. The same posed geometry
casts shadows and appears in captures, albums and interactive play.
`actor_triangles` includes the generated details and all placements.
The profiler includes `pose_ns` in `total_ns`.

## Interchange

The work file has an eight-byte `TVPART01` signature and a little-endian
u32 part count. Each part has a 24-byte zero-padded ASCII name and a
u32 triangle count. Each triangle has three corners in order. A corner
stores seven little-endian binary32 values for position, unit normal
and bend weight, then five bytes for the surface, palette slot and
three colour channels. Local axes use metres with Y up. The warden and guardian face negative
Z. Timber Crossing characters face positive Z. The bridge converts to
and from the Z-up editing convention.

## Compiled asset

The viewer reads `TVRIG001`, a u32 part count and a sequence of parts.
Each part holds the name, u32 vertex and triangle counts, packed
vertices and three zero-based u16 indices per triangle. Each vertex
contains three signed 16-bit coordinates scaled by 8192, a surface
byte, a palette byte, three signed normal bytes scaled by 127, an
unsigned bend weight byte, RGB and one reserved byte. Integers use
little-endian order. A different layout requires a new signature.
Keep new assets local until validation and review are complete.

Allow up to 128 parts, 65,536 vertices per part and 250,000 triangles
per file. The packer rejects non-finite or out-of-range positions,
invalid normals, duplicate names and unsupported material encodings.
It drops triangles with repeated positions after quantization and
preserves corners with different normals, weights or finishes.

## Warden measurements

The [wind study](wind.md) uses the warden with digest prefix
`5ff5051607ccc290`. That export added bend weights to the locks on
the mask. Repacking the same corners on Windows and Linux changed
only 756 weight bytes relative to the earlier model. The facial
features, the hair roots and the sabre remain rigid.

The following measurements used the earlier warden with digest
prefix `6a993900649212c9`. In a 360-frame
release encounter run on Windows Vulkan (RTX 4070 Ti), the peak moving
geometry was 121,211 triangles. The viewer allocated 553,752 bytes for
the part library, two 65,536-byte command buffers and 14,548,992 bytes
for moving vertices. The median and 99th percentile of synchronized
[frame time](rendering.md) were 2.67 and 3.02 ms at 1280 by 720 in the
default configuration. The lean run gave 1.69 and 2.09 ms. Full quality
with the 24 MiB encounter archive gave 2.25 and 2.80 ms. These are
short local samples, subject to cache state and scheduling. All three
traces matched the same input run at `1c52011`.

Windows Vulkan and Linux software Vulkan passed 42 paired capture
comparisons, with strict local repeats and matching encounter prefixes.
The four study images also repeated exactly on each machine. No
cross-adapter pixel identity is required.

## Guardian measurements

The 3,600-tick script exercises all three attacks, both crown heights
and defeat. The local test checks all 29 placements at every tick, the
live crown centre, shutdown of the guardian lights and the unchanged
encounter digest. Check one-tick windups and the minimum two-tick active
interval separately. The foreleg lift reaches one at the start of the
crash and falls back to zero by the end of its active interval.

The earlier guardian (`d66dfb2c5ee9489e`) and warden before the crest
change peaked at 193,701 moving triangles in a 360-frame release run
on the same Windows GPU. The default, lean and 24 MiB mesh
archive runs had median frame times of 2.18, 1.46 and 1.90 ms. The
corresponding 99th percentiles were 2.70, 1.90 and 2.43 ms. The three
traces matched the warden run. That shared part table took 1,670,872
bytes. Timings include other work on the rendering thread and vary with
the machine. The numbers do not isolate the cost of a single model.

Re-exporting from the saved Blender file and packing the same corners
on Windows and Linux reproduced the compiled asset. The four local
studies repeated on both adapters. Six encounter captures and a
traversal capture passed 45 portable image comparisons, with matching
command prefixes for the encounter. These checks included the missing
player interval, recovery, attack frames, night lighting and defeat.
