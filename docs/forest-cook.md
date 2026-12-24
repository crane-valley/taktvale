# Cook a Fir Creek client

[Runtime JSON inventory](runtime-json.md) · [Walking and editing](fir-creek.md) · [Windows player](direct-forest.md)

Cook a fixed version of the forest when players will open the same world
many times. Keep the scene and effects in source control. The player
can open two generated files and skip scene, emitter and pack directory
JSON parsing, static placement and terrain sampling. Walking, lighting,
wind, particle simulation and mesh streaming continue to run live.
This product is for presentation. It has no authority over a multiplayer
simulation, save or replay.

## Try it

Follow the [dedicated build](direct-forest.md#dedicated-player) through
the definition of `$Fir`. Use a trusted [local pack](forest-pack.md),
the repository root, PowerShell and new output names on a filesystem
with hard links. The following offline steps need no GPU.

```powershell
$Library = Join-Path $HOME 'forest-v3.tvf'
$Site = Join-Path $HOME 'creek.tvfc'
$Source = @('--effects', 'viewer/effects/fir-creek.json', 'creek', '--scene', 'viewer/scenes/fir-creek.json')
& $Fir creek reindex $Pack $Library
if ($LASTEXITCODE) { throw 'Reindex failed' }
$Cook = & $Fir @Source cook $Library $Site | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Cook failed' }
$Id = $Cook.manifest_blake3_256
$Ready = @('creek', '--cooked', $Site, $Id)
& $Fir @Ready validate $Library
& $Fir @Ready inspect $Library
```

`reindex` preserves the raw or compressed payload. Run it once per
library revision. `cook` checks the pack, resolves the scene, builds
both terrain levels and verifies the output. Both writers use a private
sibling, [exclusive creation](https://doc.rust-lang.org/std/fs/struct.File.html#method.create_new)
and a hard link to publish a new file. Use a directory that only the
producer can modify. Keep the expected manifest ID with the release
metadata and obtain it through a trusted channel. A checksum supplied
by the same untrusted party as the data cannot authenticate a release.

On the Windows client, use a limited preview or take a photograph.

```powershell
& $Fir --quality lean @Ready --size hd --fps 30 play $Library
& $Fir @Ready --size hd --tick 146 shot $Library camp creek-photo
```

After editing either JSON file, cook a new site and use its new ID.
Changing the library also requires a fresh site. Mixing a cooked site
with `--scene`, `--look` or `--effects` fails. The editable route
remains available with `& $Fir @Source --fps 30 play $Pack`.
Capture reports still describe the scene and effects in JSON. Use the
source workflow for edits and retakes. To check a local edit, change the
first sun angle to 24, pass the new scene to the cook and compare again.

```powershell
& $Fir @Source set /sky/sun_degrees/0 24 new-sun.json
$Edited = @('--effects', 'viewer/effects/fir-creek.json', 'creek', '--scene', 'new-sun.json')
$New = & $Fir @Edited cook $Library new-sun.tvfc | ConvertFrom-Json
& $Fir @Edited compare-load $Pack $Library new-sun.tvfc $New.manifest_blake3_256 1
```

### Ship the default scene

Use the dedicated player manifest and an original CC0 pack accepted
by the [native kit](direct-forest.md#offline-kit). The kit builder does
its own conversion, cooks the built-in scene and effects, and checks the
extracted copy. Prepare the [artifact launcher](artifact-retention.md#project-commands)
from the repository root. It prints the retained package directory.

```powershell
& $Artifacts project $Scratch . playkit fir-creek --fir-creek-cooked $Pack
```

Extract the complete ZIP under `dist` and open `Taktvale/Preview.cmd`.
All ten shortcuts pin the site. The kit includes `fir-creek.tvf` and
`fir-creek.tvfc`. FPS settings in `display.json` remain editable.
`kit.json` records provenance. The original editable kit still builds
with `--fir-creek-native`. Existing players need their original packs.

## What is on disk

The [field reader](../viewer/src/forest_pack/fields.rs) uses explicit
little-endian integers and [binary32](https://doc.rust-lang.org/std/primitive.f32.html#method.from_le_bytes),
bounded reads, finite numbers and length-prefixed UTF-8 names. No native
struct layout or pointer appears on disk.

- **[TVFIR003](../viewer/src/forest_pack/directory.rs)** replaces the
  JSON table of TVFIR001 and TVFIR002. The final 44 bytes hold its u32
  length, SHA-256 and eight-byte tag. The reader bounds the pack to
  768 MiB and the directory to 1 MiB. It checks sorted tables for up to
  64 materials, four skies and 160 models. Each level has a stored range,
  a possible decoded digest and up to 16 groups with numeric material
  slots. The reader reconstructs the existing in-memory index. Texture
  and geometry ranges retain their offsets, verification and codecs.
  The two older readers still work, including their JSON tables.
- **[TVFC0001](../viewer/src/expedition/creek/cooked.rs)** starts with
  its eight-byte tag and the exact TVF directory SHA-256. Three pairs
  of u32 byte length and [BLAKE3-256](https://docs.rs/blake3/1.8.9/blake3/fn.hash.html)
  cover metadata, Full terrain and Lean terrain in that order.
  `manifest_blake3_256` hashes this 148-byte header. The sections follow
  without padding. The player checks the header against the expected ID,
  total length, each consumed section and the directory binding before
  using the corresponding slots. `validate` checks both grids and all
  TVF pages. `inspect` needs neither terrain grid.
- Metadata holds [scene fields](../viewer/src/expedition/creek/cooked/scene.rs),
  [emitters](../viewer/src/expedition/particles/recipe/cooked.rs),
  fire and light positions, up to 8,192 obstacles and up to 90,000
  [instances](../viewer/src/expedition/creek/cooked/placements.rs)
  grouped by ordered model slot. An instance has 64 bytes for position,
  three basis vectors, tint and kind. Order inside a group is significant.
  The metadata limit is 6 MiB.
- The player reads the selected [grid](../viewer/src/expedition/creek/cooked/terrain.rs)
  on demand. One shared axis and 16 bytes per vertex preserve height,
  packed normal, tangent and relief. The reader reconstructs regular
  coordinates, UVs, padding and indices. Full has 425 × 425 vertices,
  Lean 285 × 285. Each expands to the existing 36-byte vertex format.

Changing only the text encoding would leave procedural work on every
launch. Storing expanded vertices and indices would increase reads and
duplicate regular topology. The dedicated tables keep verification and
expansion in safe Rust. They still allocate the live index, placement
groups and upload buffers. A [generated reader](https://flatbuffers.dev/languages/rust/)
could share schemas across languages but would also need the semantic
checks and grid expansion. Revisit that trade-off if a second consumer
needs a different language. No competing codec speed was measured.

## Reproduce the comparison

Use the same local drive and executable for both paths. Run
`compare-load` with the exact authoring settings and the matching site.
It first compares the full decoded index, scene, emitters, placements,
obstacles and the chosen terrain upload including indices. It then
records 1 to 32 CPU-only pairs in nanoseconds, alternating which path
runs first. Source effects are selected before timing. The cooked reader
checks the effects along with the other fields. Use `validate` to check
the actual contents of every page separately.

```powershell
foreach ($Q in 'full', 'lean') {
    & $Fir --quality $Q @Source compare-load $Pack $Library $Site $Id 10
    & $Fir --quality $Q @Source --size hd startup $Pack
    & $Fir --quality $Q @Ready --size hd startup $Library
}
& $Fir @Source --size hd --tick 466 graph $Pack walk warm source.png
& $Fir @Ready --size hd --tick 466 graph $Library walk warm cooked.png
$env:TAKTVALE_TEST_FIR_CREEK_PACK = $Pack
cargo test --release --locked --manifest-path $Player --test player cooked_site_keeps -- --ignored
```

The opt-in test needs 1 GB of private temporary space. For startup
comparisons, run each command as a fresh process, discard a warm-up
pair per quality and alternate the order of the two commands. Read
`elapsed_ns.through_first_frame`. This spans the forest command's input
phase through completion of the first offscreen walk frame at tick 0.
Process launch, global options, window creation, Present and report
writing are outside that interval. Do not add the serial CPU results
to the renderer's overlapped work.

## Results

One Windows x64 release build based on `6193b57` used the pinned
Rust nightly, eight codegen units, the kit's static runtime and the
Windows SDK 10.0.26100.0. The machine ran Windows 11 build 26300 with
an i5-13500 and an RTX 4070 Ti, driver 621.47. Both inputs were on
the same drive. No operating system or driver cache was cleared. The
machine also ran development tasks. These are local samples.

The compressed [CC0 library](forest-pack.md) used SHA-256
`f61929250e95cb7426228ae8b83d625c517dcf115577f3c5444ae19df9babb3f`.
The reindexed file had SHA-256
`3505ccfad5bd47cc12f41c233d56579a79bb0805bdcd930b9fa0343604a839db`.
The measured site manifest was
`2d3af0e4823335082bdafc52c2b84461f61fed83d8dc155e181b7def742c20d7`.

| Static data before ZIP | Source bytes | Cooked bytes |
| --- | ---: | ---: |
| Stored TVF payload | 442,764,353 | 442,764,353 |
| TVF directory | 56,337 | 17,197 |
| TVF footer | 44 | 44 |
| Scene and effects | 7,256 + 2,279 | Inside the site |
| Site header and metadata | 0 | 148 + 2,326,272 |
| Full and Lean grid | 0 | 2,891,700 + 1,300,740 |
| **Total** | **442,830,269** | **449,300,454** |

This trades 6.17 MiB more on disk for less startup work. There were
36,266 instances and 193 obstacles. All 931 walk samples were clear.
Both quality levels also matched the source for a sparse site with
1,140 instances and no effects and a dense site with 48,637 instances
and the default particle recipe. Reindexing again reproduced the same
pack. The raw library also worked,
going from 540,542,528 to 540,510,673 bytes before adding the site.

### CPU preparation

Median milliseconds per stage for ten alternating pairs. Each column
has its own median.

| Quality and input | Input | Index | Layout | Terrain | Total |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full source | 3.409 | 0.841 | 58.866 | 300.325 | 367.843 |
| Full cooked | 5.749 | 0.758 | 2.869 | 8.306 | 17.579 |
| Lean source | 4.274 | 1.095 | 88.016 | 182.036 | 271.841 |
| Lean cooked | 7.849 | 0.863 | 3.834 | 5.469 | 18.107 |

Reading and checking the larger metadata cost more. Removing placement
and terrain generation accounted for most of the gain. The measurements
do not isolate JSON parsing from filesystem or validation costs.

### First frame

Direct3D 12 at 1280 × 720 with default pipeline worker settings.
All 22 Full and 20 Lean pipelines hit the application cache. Six
measured pairs per quality used the same extracted executable.
The process CPU column includes exit. Working set is the last sampled
peak before exit, polled every 40 ms. It can miss a late peak.

| Input | Median ms | Min to max ms | Process CPU ms | Working set MiB |
| --- | ---: | ---: | ---: | ---: |
| Full source | 933.66 | 882.75–969.54 | 1,679.69 | 370.51 |
| Full cooked | 859.37 | 793.42–923.63 | 1,359.38 | 368.77 |
| Lean source | 817.13 | 753.61–857.66 | 1,382.81 | 257.82 |
| Lean cooked | 797.33 | 718.53–843.97 | 1,289.06 | 256.89 |

Full improved in six pairs, Lean in five. One Lean launch regressed
by 0.7%. Transfer counts matched within each quality. Device startup
already overlaps terrain preparation. These measurements cannot predict
cold installs, time to a visible window, frame rate or other projects.

### Visual and rebuild checks

Compare `walk` at 0 and 466 on Full and 930 on Lean, `camp` at 146 on
both and `embers` at 579 on Full. Use graph state `warm` for 466, Lean
camp and embers, and `cold` for the rest. Camera, profiles and draw
statistics matched. With standard blending 12 of 5,529,600 pixels
differed, then four in reverse order. Repeating the same source gave 16
and repeating the cooked input gave six. All differences were at most
one code value. [Split blending](particle-blending.md) reproduced all
pixels in the three affected cases.

Windows and Linux produced identical TVFIR003 files and identical
validation output when reading the same cooked site. Repeating the
Windows cook reproduced its site. The sun edit above changed metadata
and the manifest, leaving both terrain sections intact. The cook
still writes a complete site. After one warm-up, five repetitions of
`set`, `cook` and cooked `inspect` took a median 1,207 ms including
process launches. The cook accounted for a median 1,114 ms with
verification of the whole pack. For fast iteration, run from source
until a site is ready to publish. Stale IDs, mismatched directories
and mixed authoring inputs failed.

Independent cooks can differ in floating-point placement, sampled
heights and vertex packing. Settings and obstacles matched. Compared
with the Windows release site, a Linux debug cook changed 600 Full and
161 Lean vertex records with a maximum height delta of 0.00000382 m.
Even a Windows debug cook changed 34,724 Full and 14,625 Lean records,
with a maximum height delta of 0.00004483 m. Both comparisons count
only the 16-byte records. The Windows debug cook also had different
axis bytes. The release player validated both files with their own
manifest IDs. Distribute a single verified artifact and pin its ID.
Use the same build for the strict `compare-load` check. Keep gameplay
identity independent of these presentation tables.
