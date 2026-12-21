# Local Virtual Assets

This tool stores immutable originals and fills a separate verified
cache. Descriptions and both data directories must be independent.
The caller supplies all root paths as absolute paths on local storage.
Use private directories in one trusted writer domain.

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
The optional settings are a numeric `scale` from 0.0001 through 10,000 and a boolean
`flip_v`. No settings execute commands or select a path, URL, or
backend. There are no importers in this tool.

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
The trial omits importers, compression, distribution, remote providers
and garbage collection. See the [Windows and Linux checks](../../docs/virtual-assets.md#local-acceptance).
