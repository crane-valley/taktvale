# A portable Emberford expedition

Cook a full guide or a recorded prefix into one small, verified file.
Use the same file in a headless check on Windows or Linux and in the
[native Windows player](../../docs/bellback-stage.md). Take over a seat,
capture a shot and export a normal save. Keep the source and the trusted
file ID. The distribution format is optional.

To inspect a single four-seat input without replaying the rest, build
a [range index](../../docs/cooked-ranges.md) from the verified product.
The same tool can query an Alder Reach plan or extract the two sections
of a portable game independently.

For branching adventures, see [cook a campaign](CAMPAIGN.md). It keeps
the route graph, depot and reusable mission templates in a separate product.

## Build and check a journey

Start at the repository root with the [pinned toolchain](../../docs/development.md).
Use a fresh private output directory on a local filesystem that supports
hard links. The example uses PowerShell and the default Cargo target directory.

```powershell
cargo build --release --locked --manifest-path formats/expedition/Cargo.toml
$trip = "formats/expedition/target/release/taktvale-expedition.exe"
$source = "action/examples/emberford.json"
mkdir Journey
$meta = & $trip cook mission $source Journey/trail.tvx | ConvertFrom-Json
$id = $meta.file_blake3_256
& $trip check mission $source Journey/trail.tvx $id
& $trip run Journey/trail.tvx $id
& $trip inspect Journey/trail.tvx $id
& $trip cut Journey/trail.tvx $id 965 Journey/First.json
$part = & $trip cook save Journey/First.json Journey/prefix.tvx | ConvertFrom-Json
& $trip finish Journey/prefix.tvx $part.file_blake3_256 Journey/Continued.json
& $trip check save Journey/Continued.json Journey/trail.tvx $id
```

On Linux use `formats/expedition/target/release/taktvale-expedition`.
With a shared target directory, select the same executable in its
`release` directory. Copy just the executable and product to an empty
working directory and run `run trail.tvx ID` with the original ID.
The player and the authoring tree can be absent. Put the scene on the
client when [building a kit](../../docs/play-kit.md#cooked-expedition).

Choose one source kind.

| Kind | Accepted input | Orders baked into the file |
| --- | --- | --- |
| `mission` | A validated [Emberford mission](../../docs/emberford.md) | Run the party policy to its end, including authored overrides |
| `brief` | A mission and cue sheet | Resolve event-relative commands and replay the compiled guide |
| `save` | A local [save](../../action/src/frontier/journal.rs) or [placed checkpoint](../../docs/world-checkpoint.md) | Verify and preserve every actual order through its last boundary, including manual ones |

A published build supplies the trusted 64-character lower-case
`file_blake3_256`. It covers the **whole file**. The digest binds the bytes
to that build. It does not authenticate the publisher. Existing mission,
state and transcript identities keep their previous algorithms.
A different camera or wind preset does not change the shared file.

- `schema` lists positional arguments, the format and the size limit.
  Each command writes one JSON reply to standard output.
- `run` verifies and replays, then reports the ending camp, progress, stage,
  clocks and turn encoding. `inspect` adds the resolved mission. Use
  `export FILE ID NEW_SAVE` to recover the recorded lanes and any placement.
  Neither view can recover the author's original cues or formatting.
- `check` compares two histories of the same mission in lockstep. It
  checks the four orders, events, contact probes, expedition and encounter
  states, wildlife digest and trace at every step, then both records.
  Exit 0 indicates success. Exit 3 identifies a difference and its first
  input, or the shorter length for an end mismatch. A recording-level
  mismatch such as a changed origin uses input zero. Exit 2 covers errors,
  including invalid saves, different missions and unexpected product IDs.
- `cut` keeps inputs strictly before the requested boundary. `finish`
  preserves the supplied prefix and generates the suffix with the party
  policy. Later manual actions are unknowable from the prefix. A complete
  prefix passes through unchanged. Output files use fresh names.
- `taktvale-bellback --cooked FILE ID --scene SCENE plan` produces a shot
  list. Replace `plan` with `inspect 965`, `shot 965 Contact.png`, `watch`
  or `play Takeover.json`. The road needs an expedition scene. A lake scene
  selects the battle only and a short prefix may have no battle yet.
  Verified local saves, placed saves and cooked inputs all accumulate
  private camera marks in one replay. A failing suffix discards the marks.

## TVTRIP01

Integers are little-endian. There is no padding or native struct dump.
The file is bounded at 128 KiB with up to 36,000 four-seat turns. Reject
reserved bytes, unknown tags, noncanonical commands and trailing data.
One range covers this small product. To retrieve or rebuild individual
combat tables, use the [standalone encounter](../encounter/README.md).

| Field in read order | Layout |
| --- | --- |
| Header | Eight ASCII bytes `TVTRIP01`, u32 turn count, u8 placement flag, u8 turn encoding, two zero bytes |
| Evidence | Three raw 32-byte digests in mission, trace, state order |
| Optional placement | When flag 1, three i64 world coordinates in 1/4096 m units and a u64 first world tick. Flag 0 carries no placement |
| Mission | u8 format, two u8 gear costs, two u8 fire costs, u16 chill interval. Format 2 adds the 32-byte dispatch and u8 timber, stone and berries. Four spawn cells follow |
| Terrain | Five u8 values for herd, river half-width, hill, prop and site counts, then u32 seed, i32 radius and i32 river Z |
| Tables | Hills use a cell, u8 radius and i16 rise in cm. Props use a cell and u8 kind. Each site has a cell, u8 kind and u8 name length. Append all name bytes in table order |
| Routes | Four u8 lengths followed by u8 indices into the site table, concatenated in seat order |
| Authored controls | u16 count. Each row holds u16 starting tick, u16 duration, u8 seat and u8 input code in increasing (tick, seat) order |
| Fight | u16 byte length and a verified `TVENCT01` with rules, tick limit, guardian and weapons. The outer game owns scheduling. Reject inner repeats, offline seats and overrides |
| Accepted orders | The rest of the file. Encoding 0 stores one three-byte word per turn. Encoding 1 appends a positive u16 repeat count to each maximal run's word. Choose runs only when strictly smaller |

Cells contain i32 X and Z. The [table order](src/terrain.rs) fixes prop and
site tags. Names are 1–24 ASCII bytes. Each command word holds four
[six-bit input codes](../../action/src/frontier/journal.rs) with seat 0 in
the low bits. Value 63 is invalid. The network presence mask is outside
the save contract. The reader reconstructs existing domain types, checks
the mission digest, replays the admitted commands and validates the state
and trace. World intervals are derived again using the original clock rules.
The cooker compares the entire recovered recording before publication.

Use `cargo test --release --locked --manifest-path formats/expedition/Cargo.toml`
for malformed products, round trips, both encodings, placement and CLI
checks. Keep the JSON path for existing hosts and for rollback. This file
does not include a campaign ledger, mutable host logs, distribution
negotiation or graphics resources. Loading still reconstructs names and
lanes. Historical hashes and command responses still use JSON.

## Local checks and cost

The local corpus contained three missions across rules 1–3, two cue
sheets and twenty distinct recorded saves. It included both campaign
branches, a reconnect, placed expeditions and changes in order timing. Count one
per distinct source document. Two different sources produced the same
cooked product. The checks used one i5-13500 PC, Windows x64 and Linux
x64 under WSL, with the pinned compiler.

- The two hosts produced identical files, check results, summaries and
  exported saves for all 25 inputs. The comparisons covered 62,068 turns
  and 39,933 contact checks. The sum of compact **exported saves** was
  348,489 bytes. The sum of the corresponding products was 56,798 bytes.
  This comparison excludes programs, client assets, camera files and ZIP
  compression. The original mission documents have no recorded lanes.
- For eight cases, Windows cut the Linux product at ten boundaries,
  including both endpoints, crafting, lighting the fire, entry, battle
  and return. Linux recovered all 80 prefixes byte for byte and reached
  the same final save using scripted continuation. A different manual
  suffix can produce another outcome.
- Ten four-seat loopback runs started from an incomplete product. Two
  guests caught up from earlier input, one with a JSON save and one with
  a product. All 40 resulting saves matched their reference boundaries.
  Five Linux-host runs included two Windows clients each. Five Windows
  hosts used Windows clients. In the first trial Linux could not reach
  Windows loopback in this NAT configuration. Two local guests took those
  seats. This does not establish connectivity between physical machines.
- On an RTX 4070 Ti, D3D12 inspection reports and PNG files agreed at
  eight cuts, including the forge, initial hit with and without contact
  shapes, two changes in the guardian's attack pattern and the return.
  The extracted player also recorded 36 inputs under a hidden window,
  loaded the recooked partial save and continued to boundary 72.

Run this comparison on a **save**, including one recovered by `export`.
It checks equal recordings, warms both paths, then alternates the first
reader in 16 pairs. Each timed operation starts from resident bytes and
verifies the **entire** input history once. The binary reader includes
identity checking and materialization of a portable save. File I/O,
graphics and the one-time cook are outside these timers.

```sh
cargo run --release --locked --manifest-path formats/expedition/Cargo.toml --example load_cost -- Expedition.json
```

Median milliseconds for one read and replay in the local trial follow.

| Route | Turns | Binary bytes | Windows save | Windows product | Linux save | Linux product |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Cold Signal | 1,624 | 1,823 | 5.829 | 5.628 | 5.017 | 4.926 |
| Default Emberford | 3,518 | 2,739 | 27.097 | 27.037 | 21.425 | 20.975 |
| High Water lighthouse | 2,857 | 2,454 | 15.987 | 15.698 | 12.622 | 12.801 |
| Placed Emberford | 3,518 | 2,771 | 26.711 | 26.759 | 19.926 | 19.938 |

The size reduction was consistent. Timing depended on the case. The
default recording retained 14,072 bytes of lane capacity in either
format. The trial did not measure peak process memory. Preserve the
existing JSON workflow when the recording size and client data split
do not justify a separate cook.

### Player startup

A separate Windows run timed a fresh `taktvale-bellback` process from
launch through exit on `--scene scene.json plan` with the trail preset.
One warmup per path
preceded twelve groups per recording. Each of the six possible orders
ran twice. Every plan matched byte for byte. Cache contents were left
in place. These times include process startup and JSON output, with no
GPU work. The reference build verified the JSON save, then played it
again to find the camera marks.

| Route | Previous save path (ms) | Single-pass save (ms) | Product (ms) |
| --- | ---: | ---: | ---: |
| Cold Signal | 35.96 | 30.43 | 29.75 |
| Default Emberford | 77.71 | 51.26 | 51.11 |
| High Water lighthouse | 55.70 | 40.34 | 40.06 |
| Placed Emberford | 76.83 | 51.73 | 49.93 |

Indexing during verification improved the JSON path in 46 of 48
comparisons. The binary path won 28 of 48 against single-pass JSON.
Count the avoided replay as a player change shared by both formats.
A second kit reused a Linux-built product with the same inventory as
the Windows cook. Changing only the presentation altered just
`scene.json` and its manifest entry. A wrong expected ID prevented
creation of launchers and an archive.
