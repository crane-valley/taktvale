# Fir Creek asset pack

Fir Creek has its own forest library. Building the client, running other
samples or testing the packer leaves the network and the library alone.
The optional [Rust packer](../viewer/examples/forest_pack/main.rs)
prepares a local file for the renderer. It needs no window, GPU, editor,
modelling application, vendor account or game installation.

## Prepare the pack

Use the [pinned Rust tools](development.md) from the repository root.
Choose an existing private scratch directory with about 3 GB free beyond
the Cargo cache. Use a filesystem with hard links for the source cache.
The packer reads one model at a time. Allow at least 2 GB of free RAM.
The commands below run from `viewer`. Use `$HOME/fir-creek-cache` and
`$HOME/fir-creek.tvf` only if those names are available.

```sh
cd viewer
cargo test --release --locked --no-default-features --example forest_pack
cargo run --release --locked --no-default-features --example forest_pack -- list
cargo run --release --locked --no-default-features --example forest_pack -- fetch "$HOME/fir-creek-cache"
cargo run --release --locked --no-default-features --example forest_pack -- verify "$HOME/fir-creek-cache"
cargo run --release --locked --no-default-features --example forest_pack -- cook "$HOME/fir-creek-cache" "$HOME/fir-creek.tvf"
cargo run --release --locked --no-default-features --example forest_pack -- check "$HOME/fir-creek.tvf"
```

The default cook keeps geometry raw. To reduce the size of a local kit,
use [mesh compression](mesh-compression.md). You can convert an existing
pack without the source cache or cook compressed pages directly.
The optional [client cook](forest-cook.md) converts either layout to a
binary directory without changing the stored pages. Keep the original
library for older readers and for packaging.

These commands also work in PowerShell. After Cargo has populated its
cache use `--frozen` in place of `--locked` for offline builds.
Only `fetch` requests artwork. It invokes curl with its startup file
disabled and a project user agent. The 144 files total 1,483,100,790
bytes. See the [geometry](../viewer/examples/forest_pack/geometry.json),
[material and sky](../viewer/examples/forest_pack/materials-a.json) and
[remaining surface](../viewer/examples/forest_pack/materials-b.json)
pins. Each path is relative to `https://dl.polyhaven.org/file/ph-assets/`.
The local cache name, transfer size and SHA-256 are explicit.

Fetch reads one source at a time and reuses verified files. If interrupted,
run it again. If an existing file differs, inspect the source and move
the damaged file out of the cache before retrying. A changed upstream
file requires review before changing the pin. The index, material names
and glTF URIs cannot supply new network locations. Copy a verified cache
to an offline host to cook there. Use a fresh pack path each time.
A failed cook may leave an incomplete file. Only use a pack after
`check` succeeds. Keep source caches and packs outside the repository.

After the full check, [start Fir Creek](fir-creek.md) with the resulting
file. The player opens a local file and never invokes the packer.

For an optional [procedural surface comparison](procedural-materials.md#fir-creek-comparison),
use `recook-trail PACK NEW_PACK SEED` or append `--procedural-trail SEED`
to either source cook command. The default still uses the scanned ground.

## What the packer builds

- Read static glTF 2.0 mesh primitives from the pinned buffers in metres.
  Keep model-space variants separate. Ignore translations used to display
  the set. Use the base colour UV transform and build a signed tangent
  frame. The third mature fir stem has no UV attribute in the source.
  It uses a cylindrical wrap of a separate pine bark surface.
- Use lossless PNG inputs for base colour, OpenGL tangent normals, ambient
  occlusion, roughness, metallic, opacity and optional displacement.
  Store mip chains for BC3 sRGB colour and cutout alpha, BC5 normal XY and
  BC3 material channels with height in alpha. Reduce colour in approximate
  linear space and correct leaf coverage before encoding. The 1024 by 1026
  linen maps resample to a square with the edge rows intact.
- Preserve near sapling needles. For mature crowns and the next detail
  level of younger trees, fit paired textured planes to sprays in the
  supplied mesh. Retain a local pivot for branch motion. Cluster distant
  woody geometry and small props. Bake four depth-separated planes for
  each distant conifer. These reductions are visual approximations.
  They carry no collision or simulation state.
- Decode both latitude-longitude RGBE environments. Store RGB9E5 mip
  levels, a direction for the brightest high point and nine RGB diffuse
  irradiance coefficients. Limit outlier intensity in the diffuse integral
  so direct sunlight can be applied separately.

The [pack reader](../viewer/src/forest_pack.rs) bounds the directory and
validates coverage of the entire payload. It verifies individual ranges
on demand. Every mesh level has independent material assignments,
vertices, triangle indices and a digest. The full check reads every
range and validates every index. Digests detect accidental changes.
Use trusted local inputs and authenticate transferred files separately.
This importer supports the pinned data layouts and material assignments.
It does not import arbitrary scene graphs, animations or embedded code.

## Local checks

Two x86-64 release builds, one on Windows and one on Linux on the same
computer, independently cooked a byte-identical 540,542,528-byte pack.
The full file SHA-256 was
`b359a80a04db5ecd42e587828d23e5ec1d4af96bf3c4ca985ccfbbad5b9a3860`.
The [mesh-compressed variant](mesh-compression.md) of this same library
was byte-identical on both systems at 442,818,532 bytes with file SHA-256
`e98ce2fc349c256037174533014d5570525a6108cc5a25fc3d5b945e25040ea0`.
The play kit builder accepts these files and the following two exact
[outline](#compare-distant-fir-shapes) variants. The other two experimental
modes are local comparison inputs only.

| Outline file | Bytes | Full SHA-256 |
| --- | ---: | --- |
| Raw | 540,555,209 | `84fe527d696fc59b6918bf3c76496af1a6737ecbc15512d54363ac7194145097` |
| Mesh-compressed | 442,820,734 | `f61929250e95cb7426228ae8b83d625c517dcf115577f3c5444ae19df9babb3f` |

The shorter check path in the CLI reports `pack`, the SHA-256 of the
directory that includes every region digest. Check the observed result
on other toolchains before assuming byte equality.

| Default raw contents | Count | Payload bytes |
| --- | ---: | ---: |
| Surface sets with mip chains | 40 | 369,098,112 |
| Sky probes with mip chains | 2 | 22,369,624 |
| Model variants with detail levels | 81 | 149,030,208 |

The first mature fir has 4,066,119 triangles in its original twig
primitive alone. The entire packed tree has 117,564, 15,375 and 8
triangles across the three levels. Counting each of the 81 model
variants once, clamping to the last available level for each model,
gives 3,006,257, 343,823 and 127,626 triangles. Those counts measure the
library. Measure actual draws, frame time and silhouette changes on
the walking route separately.

A fetch resumed from 143 cached files, retrieved the missing glTF and
passed verification. A wrong-size input remained unchanged. A cook
refused an existing output. Separate one-bit changes to a sky, material,
mesh, directory and file signature all failed the pack check.

## Changing one asset at a time

Use [pack comparisons](../viewer/examples/forest_compare/usage.md#compare-two-cooked-packs)
to hold the executable and rendering conditions fixed. Run the same
`creek` command twice, changing only the pack and output path. Preserve
the inputs and frame schedules. Use the reported peak coordinates and
optional heatmaps to locate changes in the original images.

### Compare distant fir shapes

Append one of the following modes to `cook CACHE NEW_PACK` or
`cook-compressed CACHE NEW_PACK`. The option affects the most distant mesh
of `fir-0`, `fir-1` and `fir-2`. All four modes bake the same textures.

| Mode | Use |
| --- | --- |
| `sheets` (default) | Reproduce the four full rectangles with two triangles each. |
| `outline` | Trim transparent areas from twelve connected strips per rectangle. |
| `bands` | Keep the same subdivision as `outline` at full width to test how extra vertices change wind deformation. |
| `branches` | Repeat the middle mesh in the last slot as a high-cost visual reference. |

For example, run this from `viewer` with a verified source cache.

```sh
cargo run --release --frozen --no-default-features --example forest_pack -- cook "$HOME/fir-creek-cache" "$HOME/outline.tvf" outline
```

Open the resulting file with the same player and scene as the original.
See the [matched captures and timings](forest-canopy.md#distant-fir-outlines)
before choosing a variant. Keep the reference pack available when editing
a scene. A different pack changes the capture identity.

### Local canopy and trunk trials

Three temporary packs changed only the three mature fir models.
The first trimmed transparent margins of the far cards, cutting
12.3–23.9% of the card area and increasing each far mesh from 8 to
22–29 triangles. The second limited the modeled wind displacement error
to 6 cm and removed 0.3–6.7% of the area. The third ordered the finest
trunk vertices by first reference and folded identical records. All
628,056 indexed trunk vertex reads retained their original bytes and
triangle order. The predicted fetch benefit of reordering was a
cache-model estimate.

On Windows x64, RTX 4070 Ti, driver 621.47, alternate three pairs per
preset and view. Use the [direct queue](direct-forest.md) at 1920 × 1080
with validation off and `trace PACK queued 360 walk` or `crossing`.
Pool the 1,080 measured GPU totals per side within each row. Times are
milliseconds, reference → variant. The original and each variant had
separate baseline runs.

| Variant | Full walk p50 | Full walk p99 | Full crossing p50 | Full crossing p99 |
| --- | ---: | ---: | ---: | ---: |
| Contour | 7.366 → 7.258 | 7.954 → 7.853 | 8.128 → 8.089 | 8.333 → 8.418 |
| Wind bound | 7.383 → 7.363 | 7.987 → 7.995 | 8.188 → 8.200 | 8.443 → 8.422 |
| Trunk order | 7.388 → 7.352 | 7.949 → 7.962 | 8.181 → 8.218 | 8.396 → 8.441 |

Compare the tick 146 album at 1080p and at 1440p with calm wind,
a dusk gale walk at 1080p (`752 40 4`) and a Lean gale walk at 1080p
(`300 60 2`). Each comparison covered 124 images and 276,480,000 pixels.
The two contour packs changed 43,561 and 70,321 pixels respectively
by more than 24 RGB code values in at least one channel. The Lean clip
accounted for 38,656 and 63,907 of those pixels. The trunk comparison had
35 different pixels, all within one code value. Keep the reference cook.
A smaller displacement bound did not guarantee smaller image differences.
The trunk order did not show a consistent frame-time benefit.

The trial packs and their experimental cookers are local research inputs.
These digests identify the observations for later comparison.

| Input | SHA-256 |
| --- | --- |
| Trace and capture executable | `86b7ad4b8fb51e542b093ef20669b2c0131ce9facf75aa9a7e9f93f98b03fac8` |
| Contour directory | `22b6a2062982e3eabebae1e0ffda5b2d5caa25e37a6b5cc71054c357c1eb2d8c` |
| Wind bound directory | `4140079db8c688aa29fd61138dd75680351c3bf2295524051bd8d6a9b52734aa` |
| Trunk order directory | `fe6346ce0a89bcff59cea25f64df905d5a328ee9b59bd5e2e2c648e4176d268f` |

## Credits and terms

The standard sample uses [Poly Haven](https://polyhaven.com/) models,
textures and environments under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).
See the [asset license and site terms](https://polyhaven.com/license),
[API information](https://polyhaven.com/our-api) and
[API terms](https://github.com/Poly-Haven/Public-API/blob/master/ToS.md).
The fixed download list was prepared from the public API. It uses direct
asset URLs. No website thumbnails, gallery renders, catalog dumps, text
descriptions or third-party store assets are part of the sample.

| Source | Artists |
| --- | --- |
| [dead_tree_trunk](https://polyhaven.com/a/dead_tree_trunk) | Rob Tuytel |
| [dry_branches_medium_01](https://polyhaven.com/a/dry_branches_medium_01) | Rico Cilliers |
| [fern_02](https://polyhaven.com/a/fern_02) | Rob Tuytel, Rico Cilliers |
| [fir_sapling](https://polyhaven.com/a/fir_sapling) | Rob Tuytel, Rico Cilliers |
| [fir_sapling_medium](https://polyhaven.com/a/fir_sapling_medium) | Rob Tuytel, Rico Cilliers |
| [fir_tree_01](https://polyhaven.com/a/fir_tree_01) | Rob Tuytel, Rico Cilliers |
| [folding_wooden_stool](https://polyhaven.com/a/folding_wooden_stool) | Ulan Cabanilla |
| [forest_ground_06](https://polyhaven.com/a/forest_ground_06) | Charlotte Baglioni |
| [forest_leaves_02](https://polyhaven.com/a/forest_leaves_02) | Rob Tuytel |
| [grass_medium_01](https://polyhaven.com/a/grass_medium_01) | Rob Tuytel, Rico Cilliers |
| [hatchet](https://polyhaven.com/a/hatchet) | James Ray Cock, Ulan Cabanilla |
| [Lantern_01](https://polyhaven.com/a/Lantern_01) | Rajil Jose Macatangay |
| [monks_forest](https://polyhaven.com/a/monks_forest) | Greg Zaal |
| [moss_01](https://polyhaven.com/a/moss_01) | Rob Tuytel |
| [mossy_forest](https://polyhaven.com/a/mossy_forest) | Greg Zaal |
| [mossy_rock](https://polyhaven.com/a/mossy_rock) | Rob Tuytel |
| [pine_bark](https://polyhaven.com/a/pine_bark) | Dimitrios Savva |
| [pine_roots](https://polyhaven.com/a/pine_roots) | Rob Tuytel |
| [pot_enamel_01](https://polyhaven.com/a/pot_enamel_01) | Kuutti Siitonen |
| [river_small_rocks](https://polyhaven.com/a/river_small_rocks) | Rob Tuytel, Rico Cilliers |
| [rock_moss_set_01](https://polyhaven.com/a/rock_moss_set_01) | Kless Gyzen |
| [rock_moss_set_02](https://polyhaven.com/a/rock_moss_set_02) | Kless Gyzen |
| [root_cluster_01](https://polyhaven.com/a/root_cluster_01) | Jenelle van Heerden, Rico Cilliers |
| [rough_linen](https://polyhaven.com/a/rough_linen) | colormass, Rico Cilliers |
| [shrub_sorrel_01](https://polyhaven.com/a/shrub_sorrel_01) | Rico Cilliers |
| [stone_fire_pit](https://polyhaven.com/a/stone_fire_pit) | Sebastian Platen |
| [tree_stump_01](https://polyhaven.com/a/tree_stump_01) | Rob Tuytel |
