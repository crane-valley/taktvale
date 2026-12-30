# Procedural material cooking

Use [taktvale-procedural](../materials/procedural/src/lib.rs) from an
asset compiler. The crate has no third-party, game, renderer or platform
dependencies. A project can keep a recipe next to its other art inputs,
use its own image writer or block encoder and ship only the cooked maps.
Players, servers and replay verification need no generator.

## Use the engine

Point a Cargo path dependency at `materials/procedural` in the engine
checkout. In a Cargo-based cook tool this is a normal dependency. For a
cook example in a player package use a development dependency. The crate
documentation includes a compiled usage example.

```sh
cargo test --locked --manifest-path materials/procedural/Cargo.toml
```

1. Choose two sRGB palette endpoints and base height and perceptual
   roughness bytes. Add 1 to 16 ordered layers. `Noise` smoothly
   interpolates a signed field. `Grains` scatters rounded positive
   mounds. Use negative relief for pits. Each layer independently
   weights elevation, palette position and roughness.
2. Specify cells per edge from 1 through half the tile width. Keep
   features wider than a texel at the intended detail level. Sparse
   small grains can disappear at high frequencies. Changing layer
   order changes the seed streams.
3. Call `Recipe::cook(size)` on a power of two from 4 to 4096. The
   result holds one row-major, top-down tile with nine byte channels.
   Write the three sRGB colour bytes, three unsigned tangent-space
   normal bytes (+Y up), local occlusion, roughness and height.
   Project settings supply opacity and metalness.
4. Include `REVISION`, the seed, every recipe field in order, tile size
   and the project's encoding revision in a build key. Hash the final
   bytes for distribution. Keep the editable recipe and previous pack
   for rollback. Never reinterpret Rust struct memory as a file format.

The CPU implementation uses fixed-point interpolation, wrapped lattice
coordinates and integer square roots. Height differences across both
tile edges use neighbours on the opposite edge. `relief_scale` gives
the vertical range in thousandths of the tile width. Zero gives a
flat normal and open occlusion. The cavity term estimates local
concavity from four neighbours. Scene visibility, world scale,
colour management and mip filtering remain separate concerns.

Work is bounded by pixels times layers. The returned texels occupy
36 MiB at 2048 square and 144 MiB at the maximum size. Budget extra
memory for conversion and compression. There is no GPU scheduling,
network access, script evaluation or unbounded graph expansion.
A small CPU kernel lets a headless build reproduce the same channels
and makes it straightforward to test seam and range behaviour.

## Choice and limitations

[MapSynth](https://github.com/xirtus/Mapsynth) and its
[material evaluation notes](https://github.com/xirtus/Mapsynth/blob/main/docs/METHOD.md)
suggest testing tiled maps against scanned references and inspecting
multiple channels under the same lighting. This implementation uses
original Rust code and no MapSynth code, assets or build dependencies.
A simulation-based generator can model growth and weathering. It adds
parameters, iteration cost and potential differences between compute
backends. A GPU version would need measurements of end-to-end cook
time, readback, memory and cross-device repeatability. Neither
alternative has been benchmarked here. Scans retain irregular detail
and remain the production reference. These fields are useful
for controlled variations. They do not model recognizable leaves,
branches, sediment transport or erosion.

## Bark and rock

Start with a [preset](../materials/procedural/src/presets.rs) or mix
these signed layers into a custom recipe. The presets accept any
32-bit seed and need tiles of at least 128 pixels per edge.

```rust
use taktvale_procedural::Recipe;
let bark = Recipe::bark(4217).cook(512)?;
let mut rock = Recipe::rock(9923);
rock.light = [180, 160, 146];
let stone = rock.cook(512)?;
```

- `Pattern::Bark` forms longitudinal ridges. Put the vertical texture
  axis along the trunk. Each pair of ridges shares one wandering
  groove. The row count is a quarter of the column count rounded up,
  with a minimum of two. Secondary splits vary in depth along the grain.
- `Pattern::Rock` uses a [cellular texture](https://doi.org/10.1145/237170.237267)
  with one jittered site per cell. The distance to
  the nearest site shapes the facet. A narrow gap between the first
  and second distances cuts a joint. Wrap the site identifiers while
  measuring distances in the original neighbourhood. The fixed 5 by 5
  search lets sites range over whole cells. Limiting them to the
  middle quarter for a 3 by 3 search gave conspicuously regular paving.

All channels use the same height and tint fields as other recipes.
Revision 1 remains valid for the previous inputs. Rust consumers that
match every variant of `Pattern` need arms for the two new variants.
