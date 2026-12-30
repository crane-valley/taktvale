# Local Virtual Assets

This tool stores immutable originals and fills a separate verified
cache. Descriptions and both data directories must be independent.
The caller supplies all root paths as absolute paths on local storage.
Use private directories in one trusted writer domain.

To ship selected cooked objects, follow [Build a release](../../formats/pack/README.md#build-a-release).
Use `build-pack` and `check-pack` for staging, `load-pack` for a dependency
batch and `window-pack` to verify a product-relative range.
For [signed packs, encrypted assets and stripped executables](../../docs/release-protection.md),
add `--features release` to the asset tool build. Run `taktvale-assets release-help`
for the JSON command list and the private pipe convention.
[Package and update a player](../../docs/release-updates.md) with
`package-release`, `check-package` and `apply-update`.

## Build and run

Run the commands below from the repository root. The example uses
PowerShell and creates a new temporary demonstration directory.

```powershell
$target = Join-Path ([IO.Path]::GetTempPath()) 'taktvale-assets-demo-build'
cargo build --locked --manifest-path tools/assets/Cargo.toml --target-dir $target
if ($LASTEXITCODE) { throw 'Asset tool build failed' }
$exe = Join-Path $target 'debug/taktvale-assets.exe'
$work = Join-Path ([IO.Path]::GetTempPath()) ("local-assets-" + [guid]::NewGuid())
$store = Join-Path $work 'originals'
$cache = Join-Path $work 'cache'
$descriptions = Join-Path $work 'descriptions'
$null = New-Item -ItemType Directory -Path $store,$cache,$descriptions
$inputFile = Join-Path $work 'source.bin'
[IO.File]::WriteAllBytes($inputFile, [byte[]](1, 2, 3))
$original = & $exe register $store $inputFile | ConvertFrom-Json
if (-not $original.ok) { throw $original.error }
$id1 = '11111111-1111-4111-8111-111111111111'
$id2 = '22222222-2222-4222-8222-222222222222'
$payload = @{
    version = 1; id = $id1; type = 'binary'; dependencies = @()
    settings = @{}; source = $original.source
} | ConvertTo-Json -Depth 8
[IO.File]::WriteAllText((Join-Path $descriptions 'payload.json'), $payload)
$consumer = @{
    version = 1; id = $id2; type = 'binary'; dependencies = @($id1)
    settings = @{}; source = $original.source
} | ConvertTo-Json -Depth 8
[IO.File]::WriteAllText((Join-Path $descriptions 'consumer.json'), $consumer)
& $exe verify $store $original.source.digest $original.source.bytes
& $exe graph $descriptions
& $exe materialize $store $cache $descriptions $id2
& $exe materialize $store $cache $descriptions $id2
```

On Linux the binary has no `.exe` suffix. Use
`cargo test --locked --manifest-path tools/assets/Cargo.toml`
for the tests. Each command writes one JSON object to standard output
and exits nonzero on failure. For the example, two UUIDs share one
durable original and one cache object. The first materialization
copies that payload once. The second revalidates the cache and reports
zero transferred bytes. Replace `$store` in the last command with an
empty, existing directory to check offline reuse.

## Check coordinates and units

Use [space-info and space-probe](SPACE.md) to check source and exported
units, hierarchical transforms, contact markers and reflected surfaces.
Start with the JSON fixture or export the optional Blender scene.

## Verify selected byte ranges

Use [a range layout](examples/fir-creek-ranges.json) to give an agent a
short list of named spans. The example describes one mesh page and three
texture mips in the pack of a retired sample. Use it as a template.
The tool treats them as opaque bytes. The renderer keeps its existing
TVF reader. Use separate, local directories for original data, generated
manifests and the disposable chunk cache.

```text
taktvale-assets index-ranges LAYOUT SOURCE STORE
taktvale-assets hash-range SOURCE OFFSET BYTES
taktvale-assets plan-ranges MANIFEST MANIFEST_DIGEST CACHE ID...
taktvale-assets fetch-range MANIFEST MANIFEST_DIGEST SOURCE CACHE ID
```

With that pack (built at `dad65e3`), set `$Pack` to its absolute path.
The example keeps the trusted manifest digest alongside the layout in
this guide. For a new layout, authorize the new digest in a trusted
release or build record before passing it to consumers.

```powershell
$layout = (Resolve-Path 'tools/assets/examples/fir-creek-ranges.json').Path
$dir = Join-Path ([IO.Path]::GetTempPath()) ("ranges-" + [guid]::NewGuid())
$index = Join-Path $dir 'index'
$chunks = Join-Path $dir 'chunks'
$null = New-Item -ItemType Directory -Path $index,$chunks
$built = & $exe index-ranges $layout $Pack $index | ConvertFrom-Json
$expected = '6c5dc125b484494d0027ab540bf009768187ff4dbc33516464490bcbe5109a3c'
if (!$built.ok -or $built.manifest.digest -ne $expected) { throw 'Unexpected range manifest' }
$manifest = Join-Path $index $expected
& $exe plan-ranges $manifest $expected $chunks fir-0-spray-color-mip-5 fir-0-lod-1
& $exe fetch-range $manifest $expected $Pack $chunks fir-0-lod-1
& $exe plan-ranges $manifest $expected $chunks fir-0-spray-color-mip-5 fir-0-lod-1
& $exe fetch-range $manifest $expected (Join-Path $dir 'offline') $chunks fir-0-lod-1
```

The [read-only plan](RANGE-DEMAND.md) lists 913,492 missing bytes before
the first fetch and 4,096 afterwards. The cache can change between calls.
The first fetch stages 909,396 bytes and publishes only after a length
and digest check. The second verifies the cached object and reads zero
source bytes. To get the exact local filename, join the cache path with
`range.stored.digest` after success. A racing publisher can report
`existing` after transferring bytes to its own staging file.

- The layout specifies `version` 1, `target`, a complete trusted source
  identity and a nonempty array of `chunks`. A chunk has a unique `id`,
  `kind`, zero-based `offset` and positive `bytes`. IDs are at most 96
  ASCII lowercase letters, digits, dots, underscores or hyphens and
  start with a letter or digit. Use `common_data` for `common`, or
  `material_mip` and `mesh_page` for `client`.
- `index-ranges` validates all bounds before scanning the source once,
  including gaps. It verifies the full source and derives exact BLAKE3-256
  identities for the selected bytes during that scan. It writes a
  version 1 JSON manifest to the local store in ascending offset order.
  Each record replaces `bytes` with `stored`, `codec` (`raw`) and
  `decoded_bytes`. Compressed texture blocks retain their original bytes.
  `hash-range` reports a single span for authoring and testing.
- `fetch-range` verifies the supplied digest over the exact manifest
  bytes before parsing. On a cache miss it checks the source length
  and reads only the named range in blocks of at most 64 KiB. Its
  `source_full_verified` field is false. A different range can change
  undetected. A hash supplied alongside an untrusted file cannot
  authorize that file. Preserve the published JSON bytes including
  line endings.
- Both JSON inputs are limited to 1 MiB each. Use at most 4,096 disjoint
  spans of at most 64 MiB each, within a source of at most 4 GiB.
  Unexpected fields, overlapping spans and conflicting identities fail.
  Codecs, remote reads and official distribution formats remain open.

## Derive a cook key

Keep the recipe outside the description directory. The example uses
fixture identities for both tools and their configuration. For real
inputs, register the exact builds and a normalized configuration and
supply their distinct identities. See [cook keys](COOK-KEY.md).

```powershell
$fixture = @{ version = 'fixture-1'; build = $original.source }
$recipe = Join-Path $work 'recipe.json'
$json = @{
    version = 1; target = @{ platform = 'common'; profile = 'portable' }
    product = 'common-data'; format_version = 1
    importer = $fixture; cooker = $fixture; configuration = $original.source
    dependencies = @(@{ consumer = $id2; dependency = $id1; role = 'data' })
} | ConvertTo-Json -Depth 8
[IO.File]::WriteAllText($recipe, $json)
& $exe cook-key $descriptions $id2 $recipe
```

`cook-key` reads the declared graph and recipe. Its JSON includes
`payloads_verified: false`. Materialize and verify the inputs separately
before using any product. No command runs a cooker.

## Identify affected products

Run `taktvale-assets cook-impact OLD_DESCRIPTIONS OLD_PLAN NEW_DESCRIPTIONS NEW_PLAN`
to list the products to rebuild and explain each change. Use absolute paths
and keep both plans outside the description directories. See the
[cook impact contract](COOK-IMPACT.md) for the JSON format and its limits.

Continue the cook key example with the same graph on both sides.
Changing only the derived format should list `world.data` under `rebuild`
with a `recipe_changed` reason for `format_version`.

```powershell
$before = Join-Path $work 'old-plan.json'
$after = Join-Path $work 'new-plan.json'
$slot = @{ name = 'world.data'; root = $id2; recipe = (Get-Content -Raw -LiteralPath $recipe | ConvertFrom-Json) }
$plan = @{ version = 1; products = @($slot) }
[IO.File]::WriteAllText($before, ($plan | ConvertTo-Json -Depth 12))
$slot.recipe.format_version = 2
[IO.File]::WriteAllText($after, ($plan | ConvertTo-Json -Depth 12))
& $exe cook-impact $descriptions $before $descriptions $after
```

## Compare page layouts

Run the [offline compression experiments](PAGE-TRIAL.md) to compare
independently decodable blocks and prepare filtered mesh bytes. These
examples leave the pack and the version 1 raw range contract unchanged.
For release groups, see [independent page compression](../../docs/pack-compression.md)
for the opt-in plan field, compatible reader and reproducible comparison.

## Description and storage contract

Each description is a single UTF-8 JSON file in the supplied directory.
The `.json` extension is matched without regard to ASCII case.
The current schema requires `version`, `id`, `type`,
`dependencies`, `settings`, and `source`. Valid types are
`binary`, `material`, `mesh`, `scene`, `shader`, and `texture`.
UUIDs use the lowercase, hyphenated RFC variant, versions 1–8. A rename
does not affect dependency resolution. Dependencies are a set with
sorted traversal and serialization. Diagnostics retain the original
dependency array index. Serialization omits absent settings. The
graph checks every description for duplicate logical IDs, missing
dependencies, cycles and conflicting lengths for a single digest
before materialization.
Version 1 allows a numeric `scale` from 0.0001 through 10,000 and a boolean
`flip_v`. Both are optional. Version 2 supports meshes and scenes with
explicit `settings.space`, optional `flip_v` and no numeric `scale`.
Settings cannot execute commands or choose a path, URL or backend.

The source identity contains `algorithm` set to `blake3-256`,
`digest` with 64 lowercase hexadecimal characters, and `bytes`
with the exact source length. Files use this digest as their only
storage name. Directories are explicitly chosen by the caller and
must already exist. The graph supports at most 4,096 descriptions of
16 KiB each, 8,192 total directory entries, 64 dependencies per
description and 128 levels in a dependency chain. These are inclusive
limits. Payloads may be empty and are capped at 4 GiB. The library
checks the announced object length before scanning and probes one byte
past its end for growth. It returns verified ranges of at most 1 MiB
after comparing the whole raw object's length and digest, including
requests for an empty range.

Publication streams into a new staging file and syncs it
before creating the digest name with a same-filesystem hard link.
The final name is never overwritten. The tool reopens and checks the
file at that name, including when a concurrent request wins.
Interrupted requests can leave a `.pending-*` file. This name is never
used as a verified object. Original and cache files have independent
storage. A cache hit is read and checked before success, even when
the original is offline. Within one materialization the first request
for a digest verifies or publishes it. Later logical IDs for that
digest report existing with zero transferred bytes. A fresh
materialization checks the cache again. In a publication race the
loser can report existing with nonzero transferred bytes when it
already copied into staging. Corruption returns an error and leaves
the failing evidence in place.

Storage uses a trusted, private writer domain. Directory components
and object/description nodes are checked for symlinks and Windows
reparse points. On Windows the final file is opened without following
its reparse point and checked through the open handle. Alternate data
streams are rejected. Canonical root checks reject overlapping paths
and Windows case aliases. The tool creates store and cache objects
by copying caller-selected bytes. Publication requires hard-link
support within each root. Filesystem hard links placed by external
writers and concurrent replacement of ancestor directories fall
outside this private-directory contract. The tool syncs the staged
object and syncs the published directory on Unix. Windows power-loss
behavior has not been characterized.

Use an access-controlled root on local storage that supports
[exclusive creation](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html#method.create_new)
and [hard links](https://doc.rust-lang.org/std/fs/fn.hard_link.html).
Keep sources stable during registration. Each object is published
independently. A failed graph request may leave verified objects in
cache. Avoid deleting or rewriting them while clients are using them.
The trial omits general DCC importers, distribution, remote providers
and garbage collection. See the [Windows and Linux checks](../../docs/virtual-assets.md#local-acceptance).
