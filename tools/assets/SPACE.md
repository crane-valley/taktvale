# Check an asset's coordinate system

An export may already change the original up axis, scale or frame rate.
Record both conventions so a tool can apply the payload conversion once.
This check covers a small **evaluated** scene. The asset tool never starts
a DCC, loads application code or interprets native project files.

## Start with the checked-in example

Run from the repository root in PowerShell 7. Use the pinned Rust toolchain.
The example uses a [hand-authored rig](examples/space-rig.json) and an
[explicit space declaration](examples/space-settings.json). No DCC or GPU
is required.

```powershell
$work = Join-Path ([IO.Path]::GetTempPath()) ("taktvale-space-" + [guid]::NewGuid())
$build = Join-Path $work "build"
cargo build --locked --manifest-path tools/assets/Cargo.toml --target-dir $build
if ($LASTEXITCODE) { throw 'Asset build failed' }
$exe = Join-Path $build 'debug/taktvale-assets.exe'
$inputFile = (Resolve-Path 'tools/assets/examples/space-rig.json').Path
$profile = (Resolve-Path 'tools/assets/examples/space-settings.json').Path
```

Use this function with a fresh directory. Save the description for the
next import and keep its ID. Choose a new UUID when making another object.

```powershell
function Register-SpaceExample($folder, $sample, $settings) {
    $originals = Join-Path $folder 'objects'
    $descriptions = Join-Path $folder 'assets'
    $null = New-Item -ItemType Directory -Path $originals,$descriptions -ErrorAction Stop
    $registered = & $exe register $originals $sample | ConvertFrom-Json
    if (!$registered.ok) { throw 'Registration failed' }
    $id = '11111111-1111-4111-8111-111111111111'
    $asset = [ordered]@{
        version = 2
        id = $id
        type = 'scene'
        dependencies = @()
        settings = Get-Content -LiteralPath $settings -Raw | ConvertFrom-Json
        source = $registered.source
    }
    $asset | ConvertTo-Json -Depth 12 | Set-Content -Encoding utf8NoBOM -LiteralPath (Join-Path $descriptions 'arm.json')
    & $exe space-info $descriptions $id
    if ($LASTEXITCODE) { throw 'Space inspection failed' }
    $result = & $exe space-probe $originals $descriptions $id 0 0 0
    if ($LASTEXITCODE) { throw $result }
    $result | Set-Content -Encoding utf8NoBOM -LiteralPath (Join-Path $folder 'local.json')
}
Register-SpaceExample $work $inputFile $profile
$id = '11111111-1111-4111-8111-111111111111'
$far = & $exe space-probe "$work/objects" "$work/assets" $id 16777217 -1 -262145 | ConvertFrom-Json
if (!$far.source_verified) { throw 'Sample verification failed' }
$far.sample.frames[1].nodes[2]
```

The last command locates `left-socket`. Its world origin should be
`[16779265,3071,-262145]`. Relative to bind, the socket moved 1,536 units
along +X. In this example the joint rotates by a quarter turn and the
root moves at the same time. Inspect `triangles[1]` for the mirrored
instance. Its order is `[0,2,1]`. Reflection of geometry and the V flip
cancel in the tangent sign, which remains +1.

## Read the declaration

`space-info DESCRIPTIONS UUID` checks the graph and returns the declaration,
two conversion summaries and `source_verified: false`. It works without a
local copy of the payload. A declaration does not prove the source followed
the recorded convention.

A version 2 description requires `type` equal to `mesh` or `scene` and a
named `settings.space` object. Keep the existing UUID, dependencies and
source identity rules. A legacy numeric `settings.scale` would apply units
twice and is rejected. The optional boolean `flip_v` defaults to false for
this probe. Descriptions at version 1 retain the original validation and
cook key. A mixed graph can use both versions.

- `producer` and `exporter` are explicit versioned identifiers in the
  [cook token alphabet](COOK-KEY.md). The recipe still identifies exact
  importer and cooker builds. Neither identifier selects an executable.
- `authored` describes the original scene. `payload` describes the values
  actually stored. Each frame requires `axes`, `front`, `metres_per_unit`
  and `seconds_per_unit`. Both positive ratios use reduced pairs of unsigned
  32-bit integers, numerator first. One frame at 30000/1001 Hz thus takes
  `[1001,30000]` seconds.
- `axes` selects the signed source components for engine X, Y and Z in
  that order. Name each axis once. For example `["+x","+z","-y"]` maps
  (x, y, z) to (x, z, −y). The returned `to_engine_columns` are the columns
  of the corresponding orthogonal matrix. A negative determinant sets
  `reflected`. `front` is a signed horizontal asset direction. It never
  rotates a child, a camera or an actor automatically.
- Apply only the payload frame to the payload. Changing provenance also
  changes the [key](COOK-KEY.md). This conservatively invalidates dependent
  products even when the resulting geometry might be identical.
  [Cook impact](COOK-IMPACT.md) reports the exact before and after object.

| Example of evaluated values | Axes | Meters per unit | Time |
| --- | --- | --- | --- |
| Y-up centimeters at 24 fps | `["+x","+y","+z"]` | `[1,100]` | `[1,24]` |
| Z-up meters with +Y forward at 24 fps | `["+x","+z","-y"]` | `[1,1]` | `[1,24]` |
| Y-up meters, seconds, asset front +Z | `["+x","+y","+z"]` | `[1,1]` | `[1,1]` |

Read the actual [Maya distance and time units](https://help.autodesk.com/cloudhelp/2026/ENU/Maya-Tech-Docs/CommandsPython/currentUnit.html)
or [Blender scale](https://github.com/blender/blender/blob/main/source/blender/makesrna/intern/rna_scene.cc)
at export. Preserve the [glTF asset front and camera distinction](https://github.com/KhronosGroup/glTF/blob/main/specification/2.0/Specification.adoc#coordinate-system-and-units).
For a composed stage evaluate [stage units](https://openusd.org/release/api/group___usd_geom_linear_units__group.html)
and any reference corrections before describing the result.
The examples show explicit values. File names and tool names never imply
a conversion.

## Check a verified sample

`space-probe STORE DESCRIPTIONS UUID X Y Z` first verifies the entire
registered source against its byte count and BLAKE3-256 identity. The
tool reads at most 1 MiB from the local object. It inspects only this
object. Dependencies need their own verification. The anchor uses absolute
integer coordinates at 4,096 units per meter. Use [world coordinates](../../docs/world-conventions.md#addressing-and-precision)
for placement and binary64 for the local transforms. This is a diagnostic
for evaluation and cooking. Never feed floating-point matrices directly
into a simulation.

The [sample document](examples/space-rig.json) has its own `version` of 1.
Every matrix consists of **four columns of three numbers**. The last
column is translation. Append the implicit row `[0,0,0,1]`. Operators act
on column vectors. If B selects the payload axes and s converts to meters,
a point maps to sBp, a local linear map A to B A Bᵀ and its translation t
to sBt. The same rule applies to inverse binds. Parent transforms multiply
local transforms on the left.

- Supply 1–64 `nodes` in parent-first order. Each has a unique `id` in the
  token alphabet, an optional zero-based `parent`, a `bind` matrix, a
  `pivot` in the parent frame, `rotation_order` and local `markers`.
  Record an Euler order (`xyz`, `xzy`, `yxz`, `yzx`, `zxy`, `zyx`),
  `quaternion` or `matrix`. Evaluate pivots and joint orientation in the
  source application. Metadata is retained without another rotation.
  Supply at most 256 markers in total, including sockets, camera targets
  and sampled collision corners.
- Bind is at zero. Each of up to 64 `poses` supplies an increasing positive
  u32 `time` in payload time units and one evaluated `local` transform per
  node, in the same order. No interpolation, key reduction or physics
  happens here. Each frame returns the composed matrix, absolute origin,
  markers and the difference in grid units from the previous origin.
  Every offset is rounded once to nearest, ties away from zero, before
  adding the integer anchor. The first step is null.
- Each of up to 64 `triangles` supplies a mesh `node`, three local `points`,
  corresponding `uv` pairs, a shared face `normal` and a four-component
  `tangent` with sign ±1. An optional `skin` gives one joint and its
  `inverse_bind`. The triangle has full weight on that joint.
  `joint_world × inverse_bind` must agree with the mesh in bind pose
  within 10⁻⁶ per component. In a pose use the moved joint.
- Normals use inverse transpose. Tangents use the linear map and are
  orthogonalized against the returned normal. The determinant sign of the
  whole transform selects index order. It also changes tangent handedness.
  A vertical UV flip changes tangent handedness independently. The output
  uses the original vertex order and explicit `indices`.
- Reject unsupported shear in local matrices and inverse binds, zero
  scale, extreme values, degenerate geometry, inconsistent binds and any
  out-of-world point. Linear columns must have lengths from 10⁻⁶ to 10⁶.
  The absolute dot product of any two normalized columns of a supplied
  matrix may not exceed 10⁻⁶. The composition may introduce shear. Require
  its absolute determinant to be at least 10⁻⁶ times the product of its
  column lengths. A malformed or corrupt
  input returns a nonzero exit code and one error object without a sample.

## Use a marker in combat

[Bake a blade path](../strikes/README.md) to turn an evaluated marker
into integer samples for a four-seat expedition. Keep the original
commands, inspect which contacts changed and undo the edit.

## Place a playable room at a marker

Make `taktvale` available on the path for this step.
The [room tool](../../docs/lantern-tor.md#place-a-room-in-the-world)
accepts the same integer positions. Use the final animated socket as an
absolute spawn. This step translates the whole sample room and verifies
its route. The DCC rig itself stays outside the room.

```powershell
$socket = $far.sample.frames[-1].nodes | Where-Object id -eq 'left-socket'
$spawn = @($socket.origin.world_units)
$placed = taktvale --read-only room3 place @spawn 4294967294 --sample | ConvertFrom-Json
if ($placed.status -ne 'ok') { throw 'Room placement failed' }
$placed.scene | ConvertTo-Json -Depth 12 -Compress | taktvale --read-only room3 run
if ($LASTEXITCODE) { throw 'Room route failed' }
$placed.world
```

Expect 306 inputs, three lights and world boundary `"4294967600"`.
A valid marker may be too close to the world edge for a whole room.
Always use the game's placement check before accepting the result.

## Check Blender evaluation

Optional. Run in PowerShell 7 with Blender on the path, using the build
and registration function above. The [bridge](examples/space_blender.py)
creates its own blank scene in a background process. It creates a new
directory, writes the evaluated sample and settings and saves a native
file. The second command opens only that fixture and checks the converted
data against Blender's evaluated mesh and pose matrices. The bridge never
edits an existing project.

```powershell
$rig = Join-Path $work 'blender'
$bridge = (Resolve-Path 'tools/assets/examples/space_blender.py').Path
$flags = @('-b','--factory-startup','--offline-mode','--disable-autoexec','--threads','1')
blender @flags --python-exit-code 1 --python $bridge -- export $rig
if ($LASTEXITCODE) { throw 'Fixture export failed' }
Register-SpaceExample $rig "$rig/sample.json" "$rig/settings.json"
blender @flags "$rig/rig.blend" --python-exit-code 1 --python $bridge -- check $rig
if ($LASTEXITCODE) { throw 'Round trip failed' }
```

The fixture has a one-meter edge, an offset bone pivot, an animated
root, a left socket, a skinned triangle, a reflected nonuniform instance,
a camera and a box. Across three poses require agreement within 2 × 10⁻⁶
for matrix rows, position in meters, surface vectors and UVs, plus exact
grid values at all 24 box corners. The bridge uses Blender's own math
types for readback. It re-expresses the results in the original frame
in memory. It does not rewrite the rig or reconstruct editable keys.

In a local check with Blender 5.3.1 on Windows x64 the maximum
position error over 18 evaluated vertices, 24 corners, six other
markers and the bone pivot was below 4 × 10⁻⁸ m. All corner grid
coordinates matched. Matrix row errors stayed below 3 × 10⁻⁸ and
surface vector errors below 7 × 10⁻⁸, with identical UVs. These are
differences measured using the fixture and Blender's math types.

The fixture exercises one joint per triangle and supplied tangent data.
Multi-weight skinning, normal map sampling, arbitrary .blend, glTF, GLB
and USD readers, Maya integration and production collision cooking are
outside this check. The existing character and forest formats are unchanged.
