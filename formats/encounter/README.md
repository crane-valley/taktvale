# Cook and replay a four-player encounter

Edit [Bellback](../../action/examples/bellback.json) in JSON. Build a
small binary, check every input and contact against the source, then run
the binary from a directory without the JSON file. This experiment uses
the engine's [Rust combat implementation](../../action/src/hunt.rs) on
Windows and Linux. It requires no viewer or graphics device.

This is an opt-in common product for a single hunt. The campaign kits,
multiplayer handshake, historical transcripts and other package formats
remain unchanged. The binary contains encounter configuration and the
scripted command schedule. The simulation and built-in collision data
come from the executable. Deliver a compatible build alongside it.

## Try an edit

Run from the repository root with the [pinned toolchain](../../docs/development.md)
and PowerShell 7. Use a local filesystem that supports hard links and a
fresh output directory. Stop on a failing command.

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Join-Path ([IO.Path]::GetTempPath()) ("encounter-" + [guid]::NewGuid())
$build = Join-Path $root 'build'
$manifest = 'formats/encounter/Cargo.toml'
cargo build --release --locked --manifest-path $manifest --target-dir $build
$tool = Join-Path $build 'release/taktvale-encounter.exe'
$src = 'action/examples/bellback.json'
$file = Join-Path $root 'a.tve'
& $tool schema
$a = & $tool cook $src $file | ConvertFrom-Json
$id = $a.index_blake3_256
& $tool check $src $file $id
& $tool run $file $id
```

Change one sample of the heavy weapon. Compare a full cook with a
table-level recook, then simulate fetching only the changed ranges.

```powershell
$edit = Join-Path $root 'edit.json'
$b = Join-Path $root 'b.tve'
$full = Join-Path $root 'full.tve'
$copy = Join-Path $root 'updated.tve'
$scene = Get-Content -Raw -LiteralPath $src | ConvertFrom-Json -Depth 64
$scene.weapons.heavy.path[3][1] += 200
$scene | ConvertTo-Json -Depth 64 | Set-Content -Encoding utf8 -LiteralPath $edit
$next = & $tool recook $edit $file $id $b | ConvertFrom-Json
$next.cook
$nextId = $next.index_blake3_256
& $tool check $edit $b $nextId
& $tool cook $edit $full
$receipt = & $tool update $file $id $b $nextId $copy | ConvertFrom-Json
$receipt.read
if (@((Get-FileHash -LiteralPath $b,$copy,$full).Hash | Sort-Object -Unique).Count -ne 1) {
    throw 'Cooked products differ'
}
& $tool inspect $copy $nextId
```

All commands print one JSON object. `schema` lists argument order, limits
and exit codes. `inspect` returns the validated encounter and table spans.
`run` returns the encounter digest, final state, summary and trace in the
same fields as `taktvale hunt run`. Exit 5 means the fight completed without
a defeat. `check` requires the same normalized encounter. It compares
agent orders, events, contact checks, states and the historical transcript
fingerprint at each input. Exit 3 reports the first replay difference.
Invalid input, an incompatible source or a publication failure exits 2.

Use the **index** identity from a trusted build or manifest. Never derive
the expected digest from an untrusted incoming file. The file hash is
provided independently for delivery checks. The output path must be new.
The writer stages a complete file in the destination directory, syncs
it and creates a hard link without replacing an existing file. A failed
update cannot replace your current product. Keep the old revision until
the new release is usable.

## Use a recording in existing tools

With the variables from the first example, export the first 530 accepted
inputs. Boundary 0 is the initial state. The last valid boundary equals
the script length. A recording through boundary 530 includes input 529.
The command runs the scripted controllers from the start.

```powershell
$prefix = Join-Path $root 'prefix.tvh'
& $tool record $file $id 530 $prefix
```

With the [party tools](../../docs/party.md) and the
[reference viewer](../../docs/bellback-player.md) on the path, run any
of these checks. The first two need no graphics device. The lab uses
four seats on loopback and writes the completed recording to a new folder.

```powershell
taktvale-party replay $prefix 86
taktvale-party lab player 4 "$root/session" --resume $prefix
taktvale-3d hunt capture 86 "$root/cooked" --replay $prefix
taktvale-3d hunt capture 86 "$root/original"
taktvale-3d hunt compare "$root/original" "$root/cooked"
```

The last two commands assume the unedited sample from the same revision.
Use `lab dedicated` to include all four guests. Each host needs a compatible
build. A `.tve` is an input to the cooker and headless runner. A `.tvh` uses
the existing [TVHUNT01 recording](../../action/src/party/tape.rs) with
a canonical JSON script, four command bytes per turn and a final trace
fingerprint. It is self-contained and can expose the encounter settings.
The host and reference viewer read this recording. They do not load the
cooked tables directly.

## TVENCT01

All multibyte values are little-endian. All numbers are unsigned unless
marked signed. Units and ticks follow the selected combat rules. Each file
has a 352-byte index followed by seven contiguous tables, with no gaps
or trailing bytes. The maximum file length is 7,816 bytes. Use the
[codec](src/recipe.rs), [writer](src/wire.rs) and
[standalone directory reader](../encounter-index/src/lib.rs) together.
The reader can check the directory and selected ranges without loading
game rules. For playback, keep the [semantic checks](src/lib.rs) on the
full encounter and its dependencies before accepting it.

- The prefix is ASCII `TVENCT01`, total file size (u32), table count 7
  (u16) and zero flags (u16).
- Each directory entry has a tag and stride (u16 each), count, offset
  from file start and byte length (u32 each), then 32 bytes of BLAKE3
  over exactly that range. Empty tables still have an entry and the
  digest of empty input. BLAKE3-256 over the entire index binds the
  schema, order, sizes and range digests. Supply 64 lowercase hex digits.
- Require zero in every reserved field. Check the exact order, stride,
  count bounds and contiguous coverage before indexing any record.
  Validate numeric tags, references, path partitions and canonical
  schedules. The engine rechecks combat invariants before accepting a
  `Hunt`. The file never stores a native pointer or Rust struct image.

| Tag and table | Stride | Count | Fields in order |
| --- | ---: | ---: | --- |
| 1 encounter | 16 | 1 | Format, rules, content, repeat (four u8, repeat 0 or 1), ticks and health (u32), pace and approach (u16) |
| 2 moves | 16 | 1–8 | Eight u16 values for pattern (sweep 0, crash 1, ripple 2), windup, active, recovery, reach, radius, damage and zero |
| 3 phases | 24 | 0 or 2–5 | Threshold (u32, zero for opening), cycle length (u8), three zeros, 1–16 move indices (u8) padded with zeros to 16. Rules 3 only. |
| 4 weapons | 16 | 2 | Light then heavy. Eight u16 values for windup, recovery, cost, damage, radius, first path record, record count and zero |
| 5 path | 8 | 2–128 | Four signed i16 values for window, side, height and forward. Cover exactly the light then heavy paths. |
| 6 overrides | 12 | 0–256 | Start and duration (u32), slot (u8), x and z (signed i8), button (u8, wait 0, light 1, heavy 2, dodge 3, jump 4) |
| 7 offline | 12 | 0–256 | Start and duration (u32), slot (u8), three zero bytes |

Both schedules are sorted by start input then slot. A phase refers to
the move table in this specific product. A weapon refers to a contiguous
path span. No table ID escapes into a save as a persistent object ID.
See [guardian phases](../../docs/guardian-phases.md) for the selection rules.

## Two different operations

`recook` verifies the old product, validates the edited source, compares
typed inputs to each encoder, and copies eligible prior tables while
rebuilding the index. Changing path length invalidates the weapon offsets
as well as the samples. A reordering of nonoverlapping commands that
normalizes to the same schedule can reuse every table. The result must
round-trip to the complete new script. For small inputs, checking the old
revision can cost more than encoding all seven tables. Prefer `cook` for
a simple local build.

`update` reads two fixed indices and one copy of each nonempty target
table. A range with the same kind, digest and length can move in the new
file. Verify each chosen range, then validate the assembled product.
Bytes outside the selection are never trusted or needed. An update can
succeed despite damage in an unused copy. Corruption in a selected
range stops publication. The reported byte counts are application read
requests, including both indices. Physical I/O and transport overhead
depend on the delivery system.

## Local comparison

Run `cargo test --locked --manifest-path formats/encounter/Cargo.toml --all-targets`.
The [contract tests](tests/cook.rs) cover canonical encoding, individual
byte changes, truncation, invalid tables with recomputed digests, schedule
bounds, partial retrieval and recooking. The [CLI test](tests/cli.rs)
removes its local source before replay and checks failure without replacement.

On Windows x64 and Linux x64 under WSL, six inputs covering rules 1–3,
an edited four-seat schedule, a weapon sample edit and a phase threshold
edit each ran for 3,600 inputs. All 21,600 input boundaries and 19,619
contact checks agreed across source and cooked runs. The six products
matched byte for byte across OSes. The final report fields matched the
existing action CLI. We replayed the other OS's products with only the
executable and encounter files in each working directory. This exercise
used one machine. It does not measure a network service or a full client.

An additional rules 3 trial repeated the custom fight over 108,000
inputs, with one scripted absence for each seat. It completed 44 defeats
and awarded 44 rewards per seat. Together the seven trials compared
129,600 inputs and 164,508 contact checks. All eight recordings, including
incomplete prefixes, matched byte for byte between operating systems.

We resumed a rules 3 fight at boundary 530 during slot 2's absence and
the long run at 53,970 during slot 1's absence. Each prefix went from
Windows to Linux and back in independent trials, with both player and
dedicated hosts. All eight four-seat loopback sessions produced the exact
recording of a continuous run. The eight hosts and 28 guest processes
agreed on the summary and trace. These were scripted lab runs on one PC,
without a physical LAN or relay. For the unedited sample at input 86
the reference viewer on Windows produced identical color, contact and
depth images from two views with and without the exported prefix
(1280 × 720, Vulkan, RTX 4070 Ti).

For an edited 756-byte encounter the heavy sample change fetched 352
index bytes and 176 path bytes from the target. A threshold edit fetched
the same index size and 72 phase bytes. Six successive edits, including
a no-op, produced identical full, incremental and assembled products on
both systems.

### Reproduce the timing

```sh
cargo run --release --locked --manifest-path formats/encounter/Cargo.toml --example reader_cost
```

Pass `-- FILE.json` to use another script. The [example](examples/reader_cost.rs)
measures startup from resident input through construction and drop of
an engine hunt. The binary path includes index and range verification.
The source path uses the normal JSON reader. A separate comparison changes
the boss approach duration by one input. Full cook and recook include
verification of their outputs. The recook also verifies the old product.

Local release builds, i5-13500, one process at a time, default CPU
placement. Three runs rotated the workload order. Each ran 21 paired
batches of 128 operations after warm-up, alternating which path came
first. Times are medians per operation in microseconds. Script bytes
are the Rust value and its owned vector capacities. They exclude decoder
temporaries, allocator overhead, file buffers and the rest of the game.

| Input and host | Source / product bytes | Script bytes, JSON / binary | Load µs, JSON / binary | Build µs, full / recook |
| --- | ---: | ---: | ---: | ---: |
| typical / Windows | 1812 / 636 | 1168 / 1036 | 3.730 / 1.565 | 5.857 / 7.959 |
| typical / Linux | 1812 / 636 | 1168 / 1036 | 3.618 / 1.370 | 5.665 / 7.307 |
| custom / Windows | 1448 / 756 | 1368 / 1156 | 4.580 / 1.855 | 7.197 / 9.584 |
| custom / Linux | 1448 / 756 | 1368 / 1156 | 4.324 / 1.515 | 6.641 / 8.496 |
| dense / Windows | 28487 / 6840 | 7416 / 7240 | 59.130 / 6.610 | 71.276 / 78.013 |
| dense / Linux | 28487 / 6840 | 7416 / 7240 | 64.267 / 6.548 | 76.311 / 83.199 |

The typical input was the checked-in sample. Custom added the rules 3
plan from the [history trial](../../docs/runtime-data.md#emberford-history-trial)
and one override per seat. Dense replaced both schedules with 256 entries
each. Timings depend on the exact JSON formatting. The binary reader won
all 63 batches in each local comparison. Reuse at cook time was slower
here. These results exclude disk reads, gameplay, rendering and network
transfer. Keep the current product defaults and measure [larger workloads](../../docs/runtime-data.md)
before extending the format.

To reproduce both modified inputs in PowerShell 7, reuse `$src` and
`$root` from [the first example](#try-an-edit). Pass the resulting file
paths as the last argument after `--` to the command above.

```powershell
$sample = Get-Content -Raw -LiteralPath $src | ConvertFrom-Json -AsHashtable -Depth 64
$sample.rules = 3
$sample.boss.phases = [ordered]@{
    opening = @(0,1)
    shifts = @(
        [ordered]@{at_hp=1800; cycle=@(2,0,1)}
        [ordered]@{at_hp=800; cycle=@(1,2,1)}
    )
}
$sample.overrides = @(
    [ordered]@{slot=3; tick=154; ticks=45; command=[ordered]@{x=-1; z=0; button='dodge'}}
    [ordered]@{slot=1; tick=161; ticks=62; command=[ordered]@{x=0; z=1; button='heavy'}}
    [ordered]@{slot=2; tick=42; ticks=15; command=[ordered]@{x=1; z=-1; button='light'}}
    [ordered]@{slot=0; tick=300; ticks=19; command=[ordered]@{x=0; z=0; button='jump'}}
)
[IO.File]::WriteAllText("$root/custom.json", ($sample | ConvertTo-Json -Depth 64 -Compress))
$sample.overrides = @(foreach ($i in 0..255) {
    [ordered]@{slot=$i%4; tick=$i*8; command=[ordered]@{button='heavy'; x=1; z=-1}; ticks=3}
})
$sample.offline = @(foreach ($i in 0..255) {
    [ordered]@{slot=($i+1)%4; tick=$i*8+2; ticks=2}
})
[IO.File]::WriteAllText("$root/dense.json", ($sample | ConvertTo-Json -Depth 64 -Compress))
```

For the long run, start from `custom.json`, set `repeat` to true and
`ticks` to 108000. Append these three offline intervals in the order
shown. Keep the original slot 2 interval.

```json
[
  {"slot":3,"tick":25252,"ticks":102},
  {"slot":1,"tick":53948,"ticks":178},
  {"slot":0,"tick":89420,"ticks":68}
]
```
