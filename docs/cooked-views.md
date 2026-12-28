# Cooked Bellback and Emberford views

Keep a scene in version control as [editable JSON](bellback-stage.md).
Cook once for distribution or repeated loads. The player reads a bounded
binary view, checks the full [BLAKE3-256](https://docs.rs/blake3/latest/blake3/fn.hash.html)
identity, resolves the landmark references and checks the same display
constraints as the editor. The headless simulation never needs a camera.
A changed view can reuse the same trip, book, save and rules.

## Use a view

Run the [native player](bellback-stage.md) from the repository root
with new output names. The file commands also run headlessly on Linux.

```powershell
$p = 'taktvale-bellback'
$src = 'viewer/bellback/examples'
& $p scene schema
$v = & $p scene cook "$src/trail.json" Trail.tvv | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Check the scene and output path" }
$id = $v.file_blake3_256
& $p scene inspect Trail.tvv $id
& $p --view Trail.tvv $id plan
& $p --view Trail.tvv $id inspect hearth
& $p scene export Trail.tvv $id Editable.json
```

Use `--view FILE ID` instead of `--scene FILE` with the stock player,
a guide, recording, [cooked journey](../formats/expedition/README.md)
or an explicit campaign book. It works for playback, live seats and
capture. Use the road option after command-specific arguments and before
party options. The [portable game](portable-games.md) builder also accepts
it. A game supplies its own view. Authoring projects own their source
scene and continue to reject overrides.

- Obtain the expected lowercase 64-digit ID from a trusted build or
  verified kit. A digest carried solely by an untrusted file cannot
  authenticate its publisher. Cook reports both the exact source digest
  and the digest of the resulting product. Resolved defaults, values and
  meaningful list order define the product. Whitespace changes only the
  source digest.
- Source and exported scene files have a 16 KiB limit. A cook verifies
  that the checked presentation survives a complete binary round trip.
  Export normalizes formatting and defaults, checks the size and requires
  a byte-identical recook. Both commands publish a new file through the
  [expedition writer](../formats/expedition/src/output.rs). Existing files
  win. A bad ID or record fails the command without a fallback.
- Travel views keep the recorded map and mission checks. Lookup names
  stay available to `shot`, `inspect` and the camera controls. The current
  subject, held pose and event boundary come from replay. A view never
  carries transient handles, world clocks or a copy of the game state.
  Capture receipts and their self-contained retakes still use JSON.

## Ship the views

From the repository root, prepare the
[artifact launcher](artifact-retention.md#project-commands) and use the
cached Windows dependencies. The ZIP is under `dist` in the reported directory.

```powershell
& $Artifacts project $Scratch . playkit bellback --bellback-cooked
```

Build on Windows x64 with [DXC configured](direct-queue.md). Each of
the 25 launchers in the [cooked kit](../viewer/examples/playkit/BELLBACK-COOKED.md)
pins `journey.tvx` and one of four independent views. The trip, player
and tooling are shared. The packaged JSON requests serve optional clip
and branch commands. Ordinary watch and play need no scene, mission or
brief JSON files. The editable Bellback kit and workshop keep their live
source files and authoring examples.

[Expedition](play-kit.md#cooked-expedition) and [campaign book](campaign-kits.md)
launchers also pin `scene.tvv`. Those two kits keep an editable source
alongside it for existing tools. That adds the view size to the shipment.
Changes to the source take effect through explicit `--scene` commands.
Recook and specify the new ID to use the edit on the binary path.

A [TVGAME01](../formats/expedition/src/game.rs) section is opaque to
the server. The player accepts the original JSON section or TVVIEW01
after checking the file and both sections. Embedding a view changes the
section and game digests. It preserves the book bytes and the book ID.
Older players need the JSON build. The default `road build` still embeds
the original source. Opening a dropped game locally trusts the selected
file, while `--game FILE ID` pins its expected identity.

## TVVIEW01 layout

The [reader and writer](../viewer/bellback/src/scene/cook/wire.rs) use
one client-only range of at most 4,096 bytes. Its length and digest come
from the file or enclosing game. A kit binds this range and the shared
trip or book by separate IDs. No page index, alignment padding, compression
or platform-specific struct layout is needed. All multibyte fields are
little-endian. Real values preserve the finite binary32 bits via
[Rust scalar conversion](https://doc.rust-lang.org/std/primitive.f32.html#method.from_le_bytes).
All tags and counts are unsigned bytes. The byte order below is fixed.

| Field | Bytes in order |
| --- | --- |
| Header | Eight ASCII bytes `TVVIEW01`, then flags. Bits 0 through 6 select expedition, indicators, pickup, guardian motion, fighter motion, impact and dynamics. Bit 7 must be zero. |
| Display | Width and height in pixels (two u16), fps, sample count, square shadow size (u16), seat, leaves (u16), sparks. All unqualified integers are u8. |
| Main camera | Focus tag, then five f32 values for azimuth and elevation in degrees, distance and height in metres and field of view in degrees. |
| Lighting | Five f32 triples for sun direction, sunlight, sky, ground and mist, then f32 density. This ends the 106-byte fixed part. |
| Pickup | Approach and crouch in metres (two f32), lift and stow ticks. |
| Guardian | Sweep, crash and ripple tracks. Each starts with a count, followed by that many seven-byte keys. Phase 0 to 2 means windup, active or recovery. Then percent, four signed i8 degree offsets for turn, pitch, jaw and bell, and signed i8 lift percent. |
| Fighters, impact, dynamics | Two attack and reaction percentages. Hitstop ticks and three percentages for mantle, plume and dust. Two impulse and wind percentages. Absent blocks take no bytes. |
| Landmarks | Count, then each name, land seed (u32), two map cells (i32 each), form, paint, yaw in degrees (i16), signal tag and optional delay and rise ticks (u16 each). |
| Shots | Count, then each name, event tag with any payload, shift in ticks (i16) and a camera. |

Names are a length byte and 1 to 28 ASCII bytes. They start with a
lowercase letter and otherwise allow lowercase letters, digits and hyphens.
The reader checks each count against 16 before reserving rows and requires
at least one shot. It rejects truncation, trailing bytes, unknown tags,
non-finite values, duplicate names within a table and invalid bindings.

- Camera tags 0 to 4 mean court, guardian, player, pair and event. A tag
  from 5 to 20 indexes a landmark by subtracting 5. Event and landmark
  focus are shot-only.
- Form 0 or 1 selects lighthouse or windmill. Paint 0 to 3 selects
  vermilion, jade, indigo or ochre. Signal 0 omits both timings. Signals
  1 to 7 mean forge, fire, entry, defeat, return, delivery and freeze.
- Shot events 0 to 23, in order, are departure, gather, forge, fire,
  rally, return, delivery, freeze, end, entry, swing, dodge, jump, contact,
  sweep, crash, ripple, phase one through four, hurt, defeat and last.
  Event 24 adds the guardian slot, pattern (0 to 2 for sweep, crash,
  ripple) and moment (0 to 2 for cast, active, hit).

## Why a small fixed record format

The [JSON loader](https://docs.rs/serde_json/latest/serde_json/fn.from_slice.html)
fits editing and diagnostics. The player consumes the entire small view,
so the binary reader walks a bounded slice once and builds the existing
owned scene. It keeps the costs of name and vector allocations and
semantic checks. [FlatBuffers](https://flatbuffers.dev/languages/rust/)
would bring a schema compiler and generated bindings. Revisit indexed
access or shared schemas if many clients or larger libraries start
reading individual rows. No speed comparison with other binary libraries
has been made. The handwritten reader requires a new version for
incompatible changes and a fixed fixture to catch tag or layout drift.

## Reproduce the checks

Use the pinned toolchain and a single test thread for local timing. Set
the Windows SDK path as for the player. From the repository root run

```powershell
$env:CARGO_BUILD_JOBS = '1'
$env:RUST_TEST_THREADS = '1'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '8'
$env:RUSTFLAGS = '-Ctarget-cpu=x86-64 -Ctarget-feature=+crt-static'
$m = 'viewer/bellback/Cargo.toml'
$target = 'x86_64-pc-windows-msvc'
cargo test --frozen --manifest-path $m --target $target --release --all-targets
cargo test --frozen --manifest-path $m --target $target --release --bin taktvale-bellback scene::cook::tests::timing::compare_view_loading -- --ignored --exact --nocapture --test-threads=1
```

On each host run `scene cook`, exchange the files and IDs and run
`scene inspect` and `scene export`. Recook the exported files and compare
the bytes. Repeat `plan` and `inspect SHOT` with `--scene` and `--view`
on the same input. Use `shot SHOT NEW.png` on the same Windows GPU.
The [fixed layout test](../viewer/bellback/src/scene/cook/tests.rs) also
covers all optional blocks in a single scene and pins the digest
independently of edits to sample presets.

### Observations

The comparison used the scenes and original player from `77eee55` and
the TVVIEW01 implementation in this change. The ten scenes were dusk,
fighters, guardian, trail, kiln-tide, last-bell, reedglass and the scene
files in cinder-bend, knockdown and low-tide. The source files totaled
36,170 bytes. The views totaled 5,019 bytes. Windows x64 and Linux x64
agreed on the products, IDs, exports and recooks. This comparison counts
only the scene payloads. It excludes the common data and the executable.

The four stock presets on Cold Signal and the same four on a separately
cooked 3,518-input Emberford journey produced eight identical plans and
56 identical named inspections against the original Windows player.
Both hosts also agreed on the plans. D3D12 on an RTX 4070 Ti produced
byte-identical PNGs on that Emberford recording for dusk `flare`,
fighters `recoil`, guardian `sweep`, and trail `harvest`, `hearth` and
`home`. The fighters preset used 960 by 540 and the others 1280 by 720.
This is a check of six frames on one device.

The [timing test](../viewer/bellback/src/scene/cook/tests/timing.rs)
runs both loaders in the same release executable on resident bytes.
It warms each path, alternates the first path over 32 pairs and times
128 loads per sample including destruction. The binary side includes
the full identity check. The JSON side includes its existing expanded
motion budget check. Times exclude file I/O, process launch, reports,
GPU work and display. The following are median and p95 of the sample
averages in microseconds on a Windows x64 Core i5-13500, first run with
normal CPU scheduling.

| View | JSON B | TVVIEW01 B | JSON median / p95 µs | View median / p95 µs |
| --- | ---: | ---: | ---: | ---: |
| Dusk | 2,434 | 330 | 16.49 / 22.26 | 2.01 / 2.71 |
| Fighters | 2,213 | 293 | 14.84 / 19.31 | 2.08 / 3.23 |
| Guardian | 5,292 | 431 | 29.28 / 41.59 | 2.25 / 3.12 |
| Trail | 2,884 | 404 | 10.72 / 12.32 | 2.38 / 3.22 |
| Low Tide | 5,940 | 910 | 37.18 / 51.54 | 5.06 / 6.42 |

Across two normal runs and three runs restricting only the benchmark
process to logical CPU 2, the view took less time in 791 of 800 paired
samples. The second part times one view load plus verification and replay
of the same Cold Signal trip, map checks and shot resolution per sample.
In the first normal run the dusk median moved from 12.75 to 12.51 ms
and trail from 11.43 to 11.48 ms. With the trip included the binary
path was faster in 150 of 320 pairs across all five runs. Scheduling
noise was large even with affinity fixed. The results support a smaller,
faster view load. They do not establish a speedup for replay preparation,
time to first frame or gameplay. See [verified replay startup](replay-startup.md)
for the separate end-to-end measurements.
