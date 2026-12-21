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
The shorter check path in the CLI reports `pack`, the SHA-256 of the
directory that includes every region digest. Check the observed result
on other toolchains before assuming byte equality.

| Contents | Count | Payload bytes |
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
