# Character art

Keep the scene authoring tool, editable models and game data separate.
The Rust authoring tool describes original meshes. A Blender bridge
creates named local parts, materials and bend weights, supports editing,
and exports triangulated corners. The Rust packer validates those
corners before producing compact assets. Models are presentation data. They cannot supply
commands, collision geometry, damage, movement or save state.

## Inspect and rebuild

The tool is an example of the [shared view library](../viewer/presentation/Cargo.toml).
Build it from the repository root.

```sh
cargo build --locked --release --manifest-path viewer/presentation/Cargo.toml --example character-art
character-art inspect viewer/presentation/art/warden.tvr
```

Use the binary in the `examples` folder of the release directory. For an
art rebuild, choose new paths in a local scratch directory. The commands
below assume that this folder and Blender are on the command path.

```sh
character-art draft warden scratch/warden.json
blender --background --factory-startup --disable-autoexec \
    --python-exit-code 1 --python tools/art/atelier.py -- \
    scratch/warden.json scratch/warden.blend scratch/warden.parts
character-art pack scratch/warden.parts scratch/warden.tvr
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
character-art pack scratch/edited.parts scratch/edited.tvr
```

Review the part list and hash. To test an edit in a development branch,
replace the file under `viewer/presentation/art/`, rebuild the player
and repeat its captures. Update the Rust draft to
preserve the source of changes intended for distribution. The packaged
game needs neither the draft nor Blender. The tools only read trusted
local projects.

## The warden
The warden uses 18 placements from 12 source parts. Feet follow the
walk cycle and knees bend with stance height. Arms reach for the weapon
and the grip retains its length while the edge reaches the active
contact centre. The cape, feathers and tassels follow pose and replay
time through weighted offsets. The silhouette can cross the collision
capsule. Use the contact view to inspect the actual gameplay volumes.

The original model comes from the [draft](../viewer/presentation/examples/character-art/warden.rs).
The first checked export used Blender 5.3.1. Reopening the editable file
and exporting it again gave the same packed bytes. Windows and Linux
also packed the same corner file identically. The crested hat, triple
plume and embroidered mantle share the original attachment points.
The current warden has 18,412 unique vertices, 26,014 triangles and
451,072 bytes. A fully placed warden uses 30,122 triangles including
the second set of limbs.
Different DCC versions can change triangulation or normals. Compare
the compiled file on both machines when testing rendering.

## The guardian
Use `character-art draft bellback scratch/bellback.json` to create the
[guardian of Emberford](../viewer/presentation/examples/character-art/bellback.rs).
Use the same Blender bridge and packer as for the warden, and put the
result under `viewer/emberford/art/`. The asset has 11 unique parts,
43,739 vertices and 66,446 triangles in 1,098,864 bytes. Its digest
starts with `ef421ff5d4a097f5`. The game places the parts 29 times.
The flared mane moves with the cheeks, the beard follows the jaw and the
smaller bells follow the orientation of the main bell.

Six articulated legs alternate between two tripods during approach.
The shell, bell, standards and head follow the encounter. The crown
position comes from the same sphere as the combat rules. Antlers, flags
and whiskers do not extend the hit volume. Cloth movement and the jaw use
the display tick.

## Interchange

The work file has an eight-byte `TVPART01` signature and a little-endian
u32 part count. Each part has a 24-byte zero-padded ASCII name and a
u32 triangle count. Each triangle has three corners in order. A corner
stores seven little-endian binary32 values for position, unit normal
and bend weight, then five bytes for the surface, palette slot and
three colour channels. Local axes use metres with Y up. The warden and the
guardian face negative Z. The bridge converts to and from the Z-up editing convention.

## Compiled asset

The [reader](../viewer/presentation/src/parts.rs) takes `TVRIG001`, a u32 part count and a sequence of parts.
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
