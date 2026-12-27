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
and remain the production reference. The two current fields are useful
for controlled variations of granular surfaces. They do not model
recognizable leaves, branches, sediment transport or erosion.

## Fir Creek comparison

The [project recipe](../viewer/examples/forest_pack/procedural.rs)
combines six noise bands and three grain scales for the opaque
2048-square `trail` surface. It packs albedo with full coverage,
normal XY and occlusion/roughness/zero metalness/height through the
existing BC3, BC5 and BC3 mip encoders. No scene, placement, other
material or shader changes are needed.

From the repository root, use fresh paths on a filesystem supporting
hard links. Start from a verified [forest library](forest-pack.md).
Reindex the control first so both archives use TVFIR003.

```sh
forest() {
    cargo run --release --locked --manifest-path viewer/Cargo.toml \
        --no-default-features --example forest_pack -- "$@"
}
forest reindex original.tvf reference.tvf
forest recook-trail reference.tvf generated.tvf 181036
forest check generated.tvf
```

The recook consumes the original surface for integrity checking,
replaces exactly its fixed-size byte range, updates its digest and
verifies the full output before publication. It also accepts TVFIR001
and TVFIR002 inputs. It writes a complete new archive and needs that
much free disk space. The report names the generator revision, project
recipe, seed, both material digests and library identities.

With the full source cache, append `--procedural-trail 181036` after
the optional crown mode in `cook` or `cook-compressed`. This skips
decoding the trail scan. Source inventory verification still covers the
whole cache. Omitting the flag selects the original artwork.

Use the [dedicated player](direct-forest.md#dedicated-player) in
PowerShell. Set `$Fir` to the same executable for both runs.

```powershell
$env:TAKTVALE_PIPELINE_CACHE = 'off'
foreach ($pack in 'reference', 'generated') {
    & $Fir creek --exact --size hd --tick 146 shot "$pack.tvf" trail "$pack-trail"
    if ($LASTEXITCODE) { throw 'Capture failed' }
}
cargo run --release --locked --manifest-path viewer/Cargo.toml --no-default-features --example forest_compare -- pack-gallery reference-trail generated-trail review Scan Generated
```

Use [pack-images](../viewer/examples/forest_compare/usage.md#compare-two-cooked-packs)
for numerical comparisons. An exact repeat of the same pack is the
control. A difference across packs is expected. Review the foreground
and the transition to lower mip levels before selecting a recipe.
Keep these packs local. A changed pack needs its own derived data and
identity. The play kit allowlist and original packs are unchanged.

## Measured comparison

The test used the mesh-compressed [outline pack](forest-pack.md#compare-distant-fir-shapes)
with file SHA-256 `f61929250e95cb7426228ae8b83d625c517dcf115577f3c5444ae19df9babb3f`.
It exercised the local recook path without fetching source art. Both
TVFIR003 files occupied 442,781,594 bytes. Only the trail digest
changed in the directory. Of 442,764,353 payload bytes, all 425,987,153
outside the half-open range [22,369,624, 39,146,824) matched. Inside
the range 13,592,486 bytes differed. There was no storage saving.

With seed 181036, recipe trail-1, generator revision 1 and the pinned
x86-64 release builds on Windows and Linux, the full output files
matched byte for byte. SHA-256 values were
`3fd4fc8672494569698705c6b2ce2366cd9db1af7019fa5cf4f0653905007755`
for the encoded surface and
`842b315f49883cdfd3ff261dd0b96ba4f802f15a256c863e42bc6d2a86e1756b`
for the new archive.

The dedicated Windows D3D12 player on an RTX 4070 Ti captured tick 146
at 1280 by 720 with 4x MSAA, split particle blending on both sides
and the application pipeline cache off. Each Full trail shot repeated
with zero changed pixels. The table counts any pixel with a changed
RGB byte and reports mean absolute error over all 2,764,800 RGB bytes.
The last column counts pixels with a channel difference above 24.

| Camera | Quality | Changed pixels | Mean absolute error | Above 24 |
| --- | --- | ---: | ---: | ---: |
| Trail | Full | 84,529 | 0.6860 | 6,439 |
| Crossing | Full | 7,451 | 0.0128 | 9 |
| Camp | Full | 253,948 | 1.5868 | 12,864 |
| Trail | Lean | 84,157 | 0.6638 | 6,620 |

For the last row put `--quality lean` before `creek`. The generated
path looks lighter and more granular in the foreground and around the
fire. At the crossing the ground occupies much less of the image.
Whole-frame differences measure the extent of a change. Static images
on one GPU do not establish motion stability or target performance.
The comparison supports offering the recipe for iteration while
retaining the scan as the default.
