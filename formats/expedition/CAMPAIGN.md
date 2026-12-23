# Cook a branching campaign

Edit [one campaign project](../../docs/campaign-authoring.md) and keep the
scene separate. A headless process needs just the verifier, the `.tvb`
file and its trusted BLAKE3-256 identity to play all the routes. The
Windows player uses the same file with an expedition scene. Camera edits
leave both the campaign ID and the shared product unchanged.

[Copper Wake](../../docs/copper-wake.md) uses `book provision`,
`book cargo` and `book deliver` to take supplies from a settlement and
return the proceeds. These three commands accept a book or a portable game.

## From an outline to play

Use a Windows campaign book kit with the outline commands. In its
`Taktvale` directory, start with a fresh folder and the [Saltwind Watch
outline](../../docs/campaign-authoring.md#start-with-a-small-outline).
No source checkout, build tools or server are required. The standard
expedition scene works with the sample. If your scene has custom landmark
bindings, check that the selected terrain provides the referenced sites.

```powershell
New-Item -ItemType Directory Watch
$tool = ".\taktvale-expedition.exe"
$player = ".\taktvale-bellback.exe"
& $tool book outline Watch/outline.json
& $tool book compose Watch/outline.json Watch/game.json
if ($LASTEXITCODE) { throw "Review the outline and failed paths" }
$meta = & $tool book cook Watch/game.json Watch/watch.tvb | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Check the campaign project" }
$hash = $meta.file_blake3_256
& $tool book check Watch/game.json Watch/watch.tvb $hash sound,crags,narrows
if ($LASTEXITCODE) { throw "Review the comparison" }
& $player road inspect --book Watch/watch.tvb $hash
if ($LASTEXITCODE) { throw "Check the scene" }
& $player road play --book Watch/watch.tvb $hash Watch/Play
```

Omit the last path from `book outline` or `book compose` for a read-only
preview. Compose tests every available branch and writes the expanded
project only on success. Exit 2 indicates an invalid request or I/O
failure. Exit 3 reports unsuccessful routes with pointers to the outline.
Pick fresh output paths on each revision. Keep the original project,
book, hash, scene and save directory together for continued play.

## Test a valley

Use [The Reedglass Run](../../docs/campaign-authoring.md#lay-out-a-valley)
to author hills, a river, solid props, named sites and four routes.
Run in the same kit folder with a fresh `Reeds` directory.

```powershell
New-Item -ItemType Directory Reeds
$tool = ".\taktvale-expedition.exe"
& $tool book valley Reeds/plan.json
# Edit plan.json. Set the second valley's chill_ticks to 30 to try a loss.
$test = & $tool book trial Reeds/plan.json Reeds/test.tvb | ConvertFrom-Json
if ($LASTEXITCODE -notin 0,3) { throw "Check the input and output paths" }
$test.paths
$hash = $test.file_blake3_256
& $tool book atlas Reeds/test.tvb $hash lanterns,weir Reeds/return.html
if ($LASTEXITCODE -notin 0,3) { throw "Check the route and file" }
& $tool book atlas-check Reeds/test.tvb $hash lanterns,weir Reeds/return.html
```

`book valley`, `book outline` and [`book hunt`](../../docs/encounter-authoring.md)
return all three examples and the schema. Their optional output paths
select which example to save. With a custom guardian, `trial` and
`compose` report its attack names and the first contact boundaries.
`trial` accepts a valid outline even if its guided party loses. It
surveys all branches, cooks the missions, reopens the book and writes it
once. Exit 3 includes the tested product ID. Use that ID to inspect the
failure in a browser or a player. A structural error exits 2 without
writing a book. For shipment, restore the intended cold interval, run
`compose` for the success gate and `cook` for the reviewed project.
Given the same successful input, the trial and full cook agree byte for
byte.

The [matching scene](../../viewer/bellback/examples/reedglass.json)
turns four boulders into two mills and two lighthouses. In a Reedglass
kit, the builder installs this scene as `trail.json`. Use that scene
with the supplied plan or keep the landmark bindings in sync when
moving boulders or changing a seed. For unrelated layouts, omit the
scene option from `road play` to use the plain expedition scene.

```powershell
$player = ".\taktvale-bellback.exe"
& $player road inspect --book Reeds/test.tvb $hash --scene trail.json
if ($LASTEXITCODE) { throw "Check the scene and the plan" }
& $player --book Reeds/test.tvb $hash --scene trail.json --route lanterns shot willow Reeds/fire.png
& $player --book Reeds/test.tvb $hash --scene trail.json --route 'lanterns,weir' shot the-weir Reeds/ridge.png
```

## Inspect or share the journey

Generate a field atlas before opening the 3D player. Use a new file and
an ID from a trusted kit or your own build. The example uses the
Saltwind Watch product above.

```powershell
$route = 'sound,crags,narrows'
$atlas = & $tool book atlas Watch/watch.tvb $hash $route Watch/atlas.html | ConvertFrom-Json
if ($LASTEXITCODE -eq 2) { throw "Check the book, route and output" }
$atlas.visits | Select-Object id, boundary, stage, events
$atlas.visits[-1].moments | Select-Object kind, seat, boundary
& $tool book atlas-check Watch/watch.tvb $hash $route Watch/atlas.html
if ($LASTEXITCODE) { throw "Do not open an unverified page" }
```

Open the verified HTML in a current browser. It runs offline. Each
chapter opens at the forging stop if there is one. Pick an event,
drag the slider, play at 0.5× to 4× or focus on one traveler's trail.
Solid paths lead up to the selected boundary. Dotted paths show the
remaining samples. A dot and a short line locate a number that would
otherwise overlap another. The valley uses sampled terrain heights in
centimetres. The circular court is a schematic in the fight's own XZ
space. The four trails record positions in 1/4096 m. They describe the
guide's rehearsal, including warmth, supplies and the first
strike or wound. They do not show collision volumes or replace a
per-input comparison.

**Replay details** shows the book and campaign IDs, final chapter
digests and a PowerShell command for a native shot of the selected
boundary. It assumes the installed book and scene names. For an edited
project, use the paths of the matching book and scene. For example,
to photograph the first strike in the last visited chapter with the
standard expedition scene, use

```powershell
$last = $atlas.visits[-1]
$hit = $last.moments | Where-Object kind -eq strike | Select-Object -First 1
if ($null -eq $hit) { throw "No strike on this route" }
& $player --book Watch/watch.tvb $hash --scene trail.json --route $last.route shot $hit.boundary Watch/strike.png
```

The Rust tool verifies each leg with the normal replay checks. The
report contains the start, last boundary, regular samples and selected
events. Site markers use the first successful action there. Strike,
wound and knockdown markers use the first such event of each chapter.
The JSON index uses zero-based seats and site indices. The UI labels
seats P1 through P4. World ticks stay decimal strings outside the UI.
The page is capped at 8 MiB, has no external assets and needs no
network, GPU, browser or JavaScript runtime to **generate or verify**.
Treat its content as shareable only if the route, locations and story
details are safe to disclose.

For a valid unfinished prefix, `ok` is true and `complete` is false.
A lost rehearsal still creates a diagnostic page and exits 3. An
inadmissible departure, wrong book or occupied destination exits 2.
`atlas-check` regenerates the exact bytes with the local tool and returns
0 for a match, even for a loss. Check `matches`, `ok` and `complete`
separately. A different tool revision, modified HTML or different
visited route can return 3. Only visited chapters form the playback
path when an earlier loss prevents the planned suffix.

## Play, compare and continue

Run from the repository root with the [pinned tools](../../docs/development.md).
These PowerShell examples assume default Cargo output directories and a
fresh working directory on a local volume that supports hard links.

```powershell
cargo build --release --locked --manifest-path formats/expedition/Cargo.toml
$tool = "formats/expedition/target/release/taktvale-expedition.exe"
$project = "viewer/bellback/examples/low-tide/campaign.json"
$scene = "viewer/bellback/examples/low-tide/scene.json"
New-Item -ItemType Directory Crossing
$file = "Crossing/low.tvb"
$meta = & $tool book cook $project $file | ConvertFrom-Json
$id = $meta.file_blake3_256
& $tool book inspect $file $id
& $tool book check $project $file $id wharf,cedars,lighthouse
& $tool book run $file $id wharf Crossing/held.json
& $tool book resume $file $id Crossing/held.json slate,basin,lighthouse Crossing/home.json
& $tool book export $file $id Crossing/edit.json
```

Use the Linux executable `formats/expedition/target/release/taktvale-expedition`
with the same arguments. `book schema` lists the commands. A source is a
single project file or an expanded campaign directory with a manifest
and a mission per chapter. To use a player draft, pass its
`campaign.json` file. Export reconstructs the normalized project, including
missions shared by multiple chapters. Original formatting stays with the
author.

Without a route, `check` compares campaign identities. With a route it
also checks both departures, then compares commands, events, contact
probes, expedition state, combat state, wildlife and trace at each input.
It checks the placed saves and encoded progress at the end. The result
reports each visited chapter. A matching loss can pass comparison.
Inspect `outcome.ok` and `outcome.complete` for playability. To evaluate
all branches, use `book survey FILE ID`. It exits 3 if any route is blocked.

Use exit 0 for success, 2 for invalid input or I/O failure, and 3 for
a mismatch, a blocked survey or a lost rehearsal in `run` or `resume`. A lost rehearsal
does not publish a progress file. Writers stage a new file beside its
destination, sync it and use a hard link for exclusive publication.
Keep the expected IDs in a trusted manifest. A hash supplied along with
an untrusted download provides no proof of origin.

## Native Windows player

Build [Bellback](../../docs/bellback-stage.md) on Windows x64. For a road
command replace the chapter directory with `--book FILE ID`. To capture
a chapter use the last chapter of a route and supply the matching scene.

```powershell
cargo build --release --locked --manifest-path viewer/bellback/Cargo.toml
$player = "viewer/bellback/target/release/taktvale-bellback.exe"
& $player road inspect --book $file $id --scene $scene
& $player road practice --book $file $id wharf Crossing/Out --stop 29 --scene $scene
& $player road practice --book $file $id wharf,cedars,lighthouse Crossing/Back --resume Crossing/Out --scene $scene
& $player --book $file $id --scene $scene --route wharf,cedars shot mill Crossing/mill.png
& $player road play --book $file $id Crossing/Play --scene $scene
```

The player checks terrain extents and landmark bindings for every chapter
before opening a session. Directory and binary sessions can exchange
progress and paused journeys for the same campaign. Editing a mission or
the graph changes the campaign ID. Keep the earlier product and scene
to finish an existing run. Saves contain the existing replay evidence.

[Build a Windows kit](../../docs/campaign-kits.md#ship-a-binary-campaign)
to try the same product on a system without the compiler or source tree.

## Send only a change

```powershell
& $player road new Crossing/High --phases
$next = & $tool book recook Crossing/High/campaign.json $file $id Crossing/high.tvb | ConvertFrom-Json
$to = $next.file_blake3_256
& $tool book diff $file $id Crossing/high.tvb $to Crossing/update.tvp
& $tool book apply $file $id Crossing/update.tvp $to Crossing/received.tvb
& $tool book check Crossing/High/campaign.json Crossing/received.tvb $to wharf,cedars,lighthouse
```

`recook` verifies the old book, rebuilds the graph and copies an old range
when the full typed mission agrees. Its `reused_rows` are **output** row
numbers. The directory can move a mission without changing its bytes.
`diff` accepts independently cooked inputs too. Deliver the updated scene
separately if it changed. A patch needs the exact base and an independently
trusted target ID. `apply` verifies the reconstructed product before
publication. An unchanged or small file can cost less to send in full.

## Portable game layout

[Build a game](../../docs/portable-games.md) to transfer one small file
between installations. `book schema` reports the byte ceilings under
`game`. The format uses fixed little-endian lengths. BLAKE3-256 fields
are the 32 raw digest bytes. The file ID covers the whole envelope and
is supplied separately as 64 lowercase hex characters.

| Offset | Bytes | Meaning |
| ---: | ---: | --- |
| 0 | 8 | ASCII `TVGAME01` |
| 8 | 4 | Campaign size B from 1 through the current TVBOOK01 limit |
| 12 | 4 | Scene size S from 1 through 16,384 |
| 16 | 32 | Digest of the campaign |
| 48 | 32 | Digest of the scene |
| 80 | B | Unmodified TVBOOK01 bytes |
| 80 + B | S | Exact UTF-8 expedition scene JSON or a [TVVIEW01 client view](../../docs/cooked-views.md) |

The file must end at 80 + B + S. No paths, gap bytes, external
references to files or optional executable sections are interpreted.
The portable reader bounds the total length, verifies the requested ID,
checks both ranges and hashes, and verifies the embedded campaign.
`book part FILE ID book|scene NEW_FILE` publishes a selected range.
`book atlas` and `atlas-check` accept either file type and use the
corresponding player arguments. These operations treat the view as opaque.
An older player requires JSON. A binary view has its own 4 KiB limit.
The player additionally validates the scene, expedition mode, mission
extents and landmark bindings. A successful extraction or atlas check
alone cannot establish that a camera works in the player.

The existing campaign ID still binds saves. A cosmetic edit preserves
that ID and the bytes of the book. It changes the scene ID and file ID.
Keep the original game to retake an old picture. Share only the inner
product with a dedicated simulation. It has no reference to its wrapper.

We kept the two-file workflow for development and the ZIP for distribution
with executables and notices. For two small fixed sections, the 80-byte
header gives direct slices with no per-entry file names, compression or
[archive directory](https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT).
This avoids another parser in the player. The trade-off is a whole-file
check on every open and a full rewrite for a single camera edit.
The publisher uses the existing [exclusive stage](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html#method.create_new)
and hard-link procedure. It needs a local filesystem that supports links.
There is no speed claim or large-asset streaming contract here. Revisit
the choice if shipped games need additional art, compression or independent
chunk transfers.

## TVBOOK01

Integers are little-endian. There is no implicit padding or native layout.
The file limit is 16 + 9 × 40 + 16,384 + 8 × 131,072 bytes. The reader
checks the whole file, all ranges, all branches and work limits before use.

| Record | Layout in read order |
| --- | --- |
| Header | Eight ASCII bytes `TVBOOK01`, u32 row count from 2 through 9, u32 zero |
| Directory | Per row, u32 absolute offset, u32 byte count, 32 raw BLAKE3 bytes of the stored range. Nonempty ranges follow immediately in order without gaps, overlaps or trailing data |
| Row 0 | u8 campaign version, u8 chapter count from 1 through 8, u64 first world tick, depot, optional outpost, title, then one record per chapter |
| Chapter | ID, title, three i32 regions, three u32 local coordinates, u32 travel ticks, fare, pack, bounty, u8 template row, u8 choice count, ordered u8 destination indices |
| Rows 1 and up | Each distinct format-1 [mission](README.md#tvtrip01) from the mission field through its embedded encounter. Omit journey headers, placement, evidence and recorded turns |

Campaign version 1 has no outpost. Version 2 always includes the
settlement tip as 32 raw bytes followed by a u32 storehouse ID. Both
belong to row zero. The campaign project spells the tip as 64 lowercase
hex digits in `campaign.outpost.tip` and carries the numeric ID in
`campaign.outpost.storehouse`. Provisioning changes the campaign ID
and the dispatch of every chapter. It leaves mission rows intact.

Each stock has three u8 counts in timber, stone, berries order. Each
string starts with a u16 byte count followed by UTF-8. IDs retain the
24-byte slug rule. Titles retain the 80-character limit. Edges are
zero-based chapter indices and point forward. Template rows start at
one in first-use order. Duplicate mission rows and unused rows fail.
A normalized book retains the historical SHA-256 campaign identity.
JSON serialization remains in legacy length, placement and identity checks.

A patch starts with `TVBDLT01`, the raw 32-byte base and target file IDs,
then the complete target header and directory. Append each target row
whose size and digest do not match any base row, in target order. No
per-row copy instructions or unchecked offsets come from a patch.

We chose the existing mission codec and a small outer table because the
mission layout and validation already serve both platforms. Compact JSON
remains useful for editing. [FlatBuffers](https://flatbuffers.dev/internals/)
supports direct field access and [generated Rust bindings](https://flatbuffers.dev/languages/rust/).
For this bounded graph both readers must still check all routes and
placements. Adding a schema compiler would duplicate the existing mission
codec. Revisit the choice if random access or external language bindings
become necessary. No performance comparison with that library was run.

## Field atlas checks

With the campaign tools on top of the outline implementation, Windows
x64 and Linux x64 generated identical HTML and JSON for all 11 Low Tide,
High Water, Beacon Road and Saltwind Watch paths. Counting each shared
prefix again, the 37 legs covered 78,186 inputs, 22,979 map samples and
538 marks. The largest HTML file was 845,300 bytes.

To repeat the player check, inspect each distinct `moments[].boundary`
in its visit with `--book FILE ID --scene SCENE --route PREFIX inspect N`.
Compare stage, world clock, supplies, traveler warmth, HP and coordinates
with the corresponding frame in the page's JSON. For the court, use
world XZ of the fighters' feet and the guardian's XZ and HP. On the last
frame of each leg also check state and trace. All 533 distinct marked
boundaries within those visits matched. The check uses the same game
rules in both programs. It tests presentation and indexing, without
establishing correctness of those rules.

## Local evidence

On one Core i5-13500, Windows x64 and Linux x64 produced identical Low
Tide (7,259 bytes), High Water (7,331) and Beacon Road (4,962) products.
The Low Tide to High Water recook reused four of five mission rows and
matched a full cook. A 1,693-byte patch restored all 7,331 bytes on both
systems. The three campaigns have eight complete routes, with shared
prefixes counted again on each route. Measurements below used the
campaign product implementation on top of `89daad7`, before the separate
change to embedded physics rigs.

- Compared 28 legs, 59,946 four-seat inputs and 30,058 contact checks.
  All route reports matched across systems. The Windows player rehearsed
  the Linux products and wrote identical progress for each route.
- Resumed all 20 intermediate chapter boundaries in each direction. Every
  final ledger matched uninterrupted play. The player also continued a
  directory session held at input 29 using the binary.
- Six 1280 × 720 Direct3D 12 shots on an RTX 4070 Ti matched the draft
  PNGs byte for byte. They cover the wharf, mill, quarry, basin and High
  Water attack changes at boundaries 1,607 and 2,217 on the cedar route.

Run twice per project and system for 32 alternating pairs.

```powershell
cargo run --release --locked --manifest-path formats/expedition/Cargo.toml --example load_cost -- --book $project
```

| Campaign | Compact JSON bytes | Product bytes | Windows JSON / binary median | Linux JSON / binary median |
| --- | ---: | ---: | ---: | ---: |
| Low Tide | 18,681 | 7,259 | 3.225 / 2.027 ms | 2.993 / 2.107 ms |
| High Water | 18,780 | 7,331 | 3.224 / 2.031 ms | 2.940 / 2.122 ms |

The release example compares in-memory loading, validation and destruction.
The binary timing includes the expected file identity check. Both paths
construct an owned book. This trial excludes file I/O, cooking, gameplay,
GPU work and process startup. It gives no estimate of peak memory,
frame rate or end-to-end speedup.
