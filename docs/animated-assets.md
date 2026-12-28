# Draw a textured, animated GLB

Use this path for a self-contained model with a PNG base colour. The
[portable reader](../viewer/presentation/src/gltf.rs) samples a pose at
an absolute time in seconds. The Windows x64 [native stage](native-stage.md)
can draw that pose in a window or return RGBA bytes. The client owns
the asset, the camera and the clock. Sampling does not advance gameplay.

## Inspect one file

Use the [external client](external-consumer.md) and the pinned Rust toolchain.
Run from the repository root. On Windows x64 set `TAKTVALE_DXC` as in the
client guide. Point `CARGO_TARGET_DIR` at your development build directory.

```sh
cargo run --locked --manifest-path tests/consumer/Cargo.toml -- inspect actor.glb rest 0
cargo run --locked --manifest-path tests/consumer/Cargo.toml -- inspect actor.glb 0 0.5
```

The first call lists `clips` as pairs of name and end time. Choose a zero-based
index for the second call. Names can repeat. Read `joints` in skin order,
`bounds` in metres, `triangles`, `parts` and `images` on stdout. Expect a
nonzero exit for a missing clip, invalid time or unsupported asset. The
reader never resolves a path from the file. On Windows x64, append a
**new** PNG filename to render an automatically framed front view on
hardware. This preview fits each pose individually. Use the fixed-camera
check below to compare movement.

```powershell
cargo run --locked --manifest-path tests/consumer/Cargo.toml -- inspect actor.glb 0 0.5 pose.png
```

Start with local, trusted inputs. Keep source assets and output directories
outside the checkout. The fixture and CI create all test geometry in Rust.

## Connect a client

Enable `gltf` on `taktvale-view`. Enable `stage` on `taktvale-d3d12` only
for Windows x64. See the [manifest](../tests/consumer/Cargo.toml) and the
[revision pinning instructions](external-consumer.md#dependency-boundary).
Pass bytes to `Model::from_glb` once. When reading a file, bound the read
as in [load](../tests/consumer/src/models.rs).

The following functions use a single model. Start with a linear stage
created by `Stage::offscreen` or `Stage::window`. Choose the view and
lighting in the caller's `Frame`.

```rust
use anyhow::Result;
use taktvale_d3d12::stage::{BaseColor, Frame, Stage, Textured};
use taktvale_view::gltf::{Model, Pose, Transform};

fn attach(stage: Stage, model: &Model) -> Result<Stage> {
    let images: Vec<_> = model.images().iter().map(|i| BaseColor {
        size: i.size,
        rgba: &i.rgba,
    }).collect();
    stage.with_base_colors(&images)
}

fn capture(stage: &mut Stage, frame: &Frame<'_>, model: &Model,
           pose: &mut Pose, seconds: f32) -> Result<Vec<u8>> {
    model.sample(Some(0), seconds, Transform::default(), pose)?;
    let draws: Vec<_> = pose.parts().map(|p| Textured {
        image: p.image,
        vertices: p.vertices,
        factor: p.factor,
        double_sided: p.double_sided,
    }).collect();
    stage.capture_textured(frame, &draws)
}
```

- Reuse `Pose::default()` scratch space. Keep one pose per simultaneous
  instance. Pass `None` for the rest pose. Each channel holds the nearest
  end key outside its range. The caller can loop by wrapping the time.
  An error leaves no drawable parts or joint frames in the output.
- The axes are right-handed and Y is up. Placement applies scale, an XYZW
  unit quaternion, then translation. `pose.joints()[i].point(local)` gives
  an attachment position in the placed frame, before inverse bind.
  Animated TRS uses the parents' transforms. Skinned vertices use the
  global joint frames and inverse bind matrices, without another mesh-node
  transform. Normals use the inverse transpose of the blended linear map.
  If the blended determinant falls within eight float epsilons of zero
  relative to the strongest joint, keep the blended position. Use that
  joint for the normal and orientation. The first influence wins ties. A reflection reverses winding.
  Sampling fails if the three corners disagree on orientation.
- To combine models, concatenate their images once and add each model's
  starting slot to its local `Part::image`. Share those slots between
  instances. For a window call `present_textured` and check `Presentation`.
  Finish the stage before closing. The [executable example](../tests/consumer/src/frames.rs)
  shares one table between two objects.
- Textured draws share the ordinary frame depth, sun and lamp shadow passes.
  They precede the HUD. The stage samples the sRGB image at the interpolated
  UV, multiplies by the linear factor and applies its linear lighting.
  Back faces disappear unless the material is double-sided. Shadow maps
  retain both sides, as for other stage triangles. The existing stage
  library key still covers the same 21 shaders. Attaching images creates
  a separate pipeline outside that library.

## Export profile

This is a subset of [glTF 2.0](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html).
Use the [Khronos validator](https://github.com/KhronosGroup/glTF-Validator)
as well as `inspect`. Validation of a general glTF file does not guarantee
that it fits this profile.

| Area | Accepted input |
| --- | --- |
| Container | GLB 2, one JSON chunk and one embedded BIN buffer. Up to 64 MiB total, 1 MiB JSON, 4,096 views and 4,096 accessors. No extra chunks, URI, extension, sparse accessor or mesh compression. |
| Scene | One scene, one mesh on one node, up to 512 nodes, all reachable. TRS or a nonsingular, decomposable static matrix. No camera or light nodes. |
| Mesh | 1–128 triangle list primitives with materials. Float positions with min/max, unit float normals and `TEXCOORD_0` (float or normalized unsigned bytes or shorts). Optional unsigned indices. Up to 262,144 source vertices and 786,432 triangle corners summed across primitives. |
| Skin | At most one skin, 1–256 distinct joints. If supplied, use exactly one float `MAT4` inverse bind per joint in skin order. `JOINTS_0` as unsigned bytes or shorts and `WEIGHTS_0` as float or normalized unsigned bytes or shorts. Four influences per vertex. Combine repeated active joints and normalize weights before export. |
| Motion | Up to 64 clips and 262,144 channel keys in total. Strictly increasing nonnegative float seconds with min/max. Float translation, rotation and scale tracks. STEP, LINEAR with short-arc rotation, and CUBICSPLINE with time-scaled tangents. No morph targets or blending between clips. Singular node transforms fail at sampling. |
| Appearance | Opaque materials, embedded 8-bit RGB or RGBA PNG base colour, UV set zero, linear repeat, one sampled level. Alpha is ignored. Export no secondary maps or tangents. Metallic and roughness scalars are checked but do not select a PBR shader. |
| Budgets | Up to 64 images, 4,096 pixels per axis, 64 MiB decoded per model. One stage holds up to 128 images and 128 MiB of their RGBA bytes. Each frame accepts up to 4,096 textured draws. Actors, textured triangle lists, HUD and constants together fit in the 32 MiB frame upload. |

## Reproduce the acceptance test

Run `consumer portable`, `consumer warp` and `consumer desktop` from the
[client guide](external-consumer.md#run-the-check) to test a clean,
revision-pinned Git dependency. For a targeted Windows check, replace
`NEW_DIR` with a fresh directory. The following use the local path dependencies.

```powershell
cargo run --locked --manifest-path tests/consumer/Cargo.toml -- models
cargo run --locked --manifest-path tests/consumer/Cargo.toml -- frames
cargo run --locked --manifest-path tests/consumer/Cargo.toml -- gallery NEW_DIR
```

`models` builds a striped fish with a weighted tail and an articulated desk
lamp with a swivelling shade. Their joint counts are two and three. The
[writer](../tests/consumer/src/glb.rs) reverses node order and interleaves
the vertex attributes. It generates 6,864 and 4,416 triangles respectively.
The check compares attachment points, every triangle corner, normals and
UVs to [independent planar rotations](../tests/consumer/src/figures.rs)
at 0, 0.5, 1.5, 2 and 5 seconds. It repeats a sample after seeking back
and rejects 12 malformed variants covering the container, layout, hierarchy,
skin, key times, image and indices.

`frames` uses WARP. `gallery` runs the same checks on hardware and writes
`fish.glb`, `lamp.glb`, `start.png` and `end.png`. The fixed camera covers
640 × 360 pixels at 166 pixels per metre. The [CPU reference](../tests/consumer/src/reference.rs)
rasterizes the original geometry at 0.5 and 1.5 seconds. It computes depth,
UVs, linear-light filtering and lighting from the original atlas and angles
without decoding either GLB. Each half needs more than 7,500 covered pixels.
Count pixels where any RGB channel differs by more than four code values
or alpha is not 255, including missing and extra pixels anywhere in the half.
The count may not exceed 0.1% of the covered area. This allows for raster
edge rules and sampling precision. More than 1,000 pixels in **each** half
must move or change colour. Seeking back must reproduce every byte.

| Local check | Fish and lamp outside tolerance at 0.5 s | At 1.5 s | Pixels changed between times |
| --- | --- | --- | --- |
| Windows x64 WARP | 1 and 1 | 3 and 1 | 32,050 and 12,197 |
| GeForce RTX 4070 Ti | 6 and 1 | 5 and 1 | 32,046 and 12,216 |

### Blender round trip

Import each generated GLB into a separate empty scene in Blender 5.3.1
at 24 fps. Disable custom bone shapes. Export frames 0–48 as GLB with
skins, UVs, normals, materials and animation. Preserve the source keys.
Turn off **Always Sample Animations** and animation size optimization.
Enable **Remove Armature Object** for these single-root rigs. The
corresponding exporter options are `export_force_sampling=False`,
`export_optimize_animation_size=False` and `export_armature_object_remove=True`.
Keep the two filenames in one new directory and run the same WARP check.

```powershell
cargo run --locked --manifest-path tests/consumer/Cargo.toml -- frames NEW_EXPORT_DIR
```

Both original files and both round trips had zero errors or warnings
in Khronos glTF Validator 2.0.0-dev.3.10. The exported pair passed the
same image check. With forced sampling enabled the fish instead exceeded
the comparison budget at 0.5 s. Re-baking an existing clip can change
its motion. Inspect the actual keys before changing a tolerance.

## Design boundaries

The [OBJ scenery path](scenery-import.md#input-contract) partitions
static geometry and preserves UV cuts. The forest pack has its own input
contract. Neither supplies this client with a general joint palette and
per-pixel base colour. This opt-in reader uses the existing Serde JSON and
PNG packages. It bounds the document and derived mesh, key and image sizes
and makes unsupported inputs explicit. That choice leaves validation and
interpolation maintenance here. Revisit the [Rust gltf crate](https://docs.rs/gltf/latest/gltf/)
before widening the format to more material or scene features.

CPU skinning keeps the pose inspectable on Linux without a graphics device.
It transforms each source vertex once per primitive and expands indices
for the existing frame slot. A full 786,432-corner pose costs 30 MiB for
that stream alone. The [D3D12 transfer](https://learn.microsoft.com/en-us/windows/win32/direct3d12/upload-and-readback-of-texture-data)
uses retained staging buffers and a single resident copy per image slot.
A separate textured pass costs another pipeline and descriptor heap
switch. Evaluate indexed resident geometry and GPU skinning for many
instances against measured upload traffic, CPU time and GPU time. The
checks above establish behaviour on two models. Throughput remains unmeasured.
