# Edit an attack and replay the same party

Use `taktvale-strike` to change the damaging point of a light or heavy
attack in [Emberford](../../docs/emberford.md). Work from the built-in
four-player guide or a verified local save. A bake produces two playable
recordings, a new mission guide and an offline path viewer. No graphics
device, editor or Blender installation is needed to bake or compare.

The tool calls the [actual combat rules](../../action/src/hunt/strike.rs).
A change affects that weapon for **every** player. The four command lanes
stay fixed for the comparison. A fresh playthrough may choose other inputs.

## Try the contact boundary

From the repository root, build with the [pinned Rust
toolchain](../../docs/development.md). These examples use PowerShell 7.
Use a fresh directory for each run.

```powershell
$lab = Join-Path ([IO.Path]::GetTempPath()) ("taktvale-strike-" + [guid]::NewGuid())
$build = Join-Path $lab 'build'
cargo build --release --locked --manifest-path tools/strikes/Cargo.toml --target-dir $build
if ($LASTEXITCODE) { throw 'Build failed' }
$strike = Join-Path $build 'release/taktvale-strike.exe'
$study = Join-Path $lab 'threshold'
$edge = & $strike edge heavy $study | ConvertFrom-Json -Depth 32
if (!$edge.ok) { throw $edge.error }
$edge.edge | Select-Object input, sample, inside_by, outside_by, inside_strike, outside_strike

$inside = & $strike bake "$study/inside" "$lab/inside" | ConvertFrom-Json -Depth 32
if (!$inside.ok) { throw $inside.error }
$outside = & $strike bake "$study/outside" "$lab/outside" | ConvertFrom-Json -Depth 32
if (!$outside.ok) { throw $outside.error }
$outside.comparison.first_changed_hits
```

Open `outside/index.html` under `$lab`. Step through the active samples
or select a point in either plot. The table shows the rightward, vertical
and forward offsets for that sample. An accepted hit may remove less HP
than the nominal damage if another player just struck the same target.

`edge light|heavy NEW_STUDY [SAVE]` finds the first accepted hit with the
chosen attack. It holds the two horizontal components fixed. For the
recorded pair of spheres, the allowed absolute vertical separation in
grid units is the integer square root of
`threshold_squared − horizontal_distance_squared`. Equality hits. Choose
the closest legal height just outside this interval, preferring the
lower height on a tie. The inside project uses the adjacent height one
unit toward the original. A unit is 1/4096 meter.

Replay both changes up to the input. Require the same earlier strikes,
the same attacker, swing, sample and target zone, and exactly the expected
vertical shift at the same target. The test fails if a different collision
preempts the requested check. The projects represent two sides of this
specific contact. Neither is a search for a winning strategy. A miss
against the crown can still hit the shell on the same input. Inspect the
actual `inside_strike` and `outside_strike` in `edge.json`, including null
when the attacker landed no hit. A source with no such hit can still be
edited with `init`.

### Reproduce a one-unit miss

With the rules 2 Cold Signal inputs from `d36be8e`, the first heavy hit
uses sample 1 on input 964. Lowering it by 3511 grid units still deals
42 to the crown. Lowering it by 3512 deals 21 to the shell instead.
At the end of the same 1624 inputs, the first party has returned to camp
and the second is still fighting with 1 guardian HP left. An unfinished
recording does not prove the party can never win.

For a repair task, give an agent the `outside` project and require the
same commands and damage parameters. Raise the selected point by one
unit, bake into a new directory and compare its `after.json` with the
inside result. Require identical bytes. For another recording, use the
measured sample and the signed offsets from `edge.json`. A change in
the opposite direction may be necessary.

## Repair a missed zone

`aim BOUNDARY SLOT crown|shell NEW_STUDY [SAVE]` targets a check in a
recorded swing. Supply the boundary **after** the input, as in
[`frontier explain`](../../docs/emberford.md#explain-a-recorded-decision).
Slots run from 0 to 3. Omit the save for the built-in Cold Signal run.

After the contact boundary example above, try the lower recording.

```powershell
$fix = & $strike aim 965 0 crown "$lab/repair" "$lab/outside/after.json" |
    ConvertFrom-Json -Depth 60
if ($LASTEXITCODE -or !$fix.ok) { throw $fix.error }
$fix.proposal | Select-Object attack, sample, height, touching_by, protected_checks, legal_choices, by
$fix.confirmed.candidate
```

For the rules 2 example, the original height of 3,388 changes by +1.
The result matches the inside recording. Read `aim.json` for the
proposal and observed hit. Edit `project/strike.json` and bake into a
new directory to explore other choices. The generated `result` folder
is a complete bake. The [Windows workshop](../../docs/play-kit.md#blade-workshop)
includes the lesson and the native player.

The solver varies just the active sample's height. It holds the
rightward offset, reach, radius, windows, damage and inputs fixed.
For each check, subtract the squared horizontal separation from the
squared sum of radii. A negative result means no height can touch.
Otherwise the integer square root bounds the vertical separation on
both sides. `touching_by` reports that inclusive range of **changes**
for the requested zone before applying other constraints.

Intersect it with the legal heights and the intervals for earlier
contacts by this weapon and sample. Exclude intervals where previous
misses would change. Protect checks by other players on this input
and preserve crown priority when targeting the shell. Choose the least
absolute change among `legal_choices` with the lower height first on a
tie. An existing hit needs zero change. The final replay checks ordered
decisions and game events before the input, the other attacks on that
input and the requested strike. Earlier measured distances can change.

A spent window cannot hit twice. A crown hit can suppress the shell
check entirely. Select an observed check with an unused window. The
solver reports an error if no eligible sample or legal correction
exists. A hit may remove less than its nominal damage. Later actions
and rewards can change. Only use results with a successful exit and
a complete `aim.json`.

## Make and undo an edit

`init light|heavy NEW_PROJECT [SAVE]` starts from Cold Signal by default.
The optional file is an expedition save, including a partial one. Keep
the original file. The tool writes its own verified copy as `original.json`.

```powershell
$work = Join-Path $lab 'swing'
$setup = & $strike init heavy $work | ConvertFrom-Json
if (!$setup.ok) { throw $setup.error }
$base = & $strike bake $work "$lab/baseline" | ConvertFrom-Json -Depth 32
if (!$base.ok -or $base.changed_samples.Count) { throw 'Baseline mismatch' }
$path = Join-Path $work 'strike.json'
$previous = [IO.File]::ReadAllBytes($path)
try {
    $track = Get-Content -LiteralPath $path -Raw | ConvertFrom-Json
    $hit = $base.comparison.before.selected_attack.first_hits[0]
    if ($null -eq $hit.sample) { throw 'No heavy hit in this save' }
    $sample = [int]$hit.sample
    $reach = [int]$base.path[$sample][3]
    $track.offsets = @(@{sample = $sample; by = @(0, 0, (-$reach))})
    $track | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $path -Encoding utf8NoBOM
    $edit = & $strike bake $work "$lab/short" | ConvertFrom-Json -Depth 32
    if (!$edit.ok) { throw $edit.error }
    $edit.changed_samples
    $edit.comparison.first_changed_hits
} finally {
    [IO.File]::WriteAllBytes($path, $previous)
}
$undo = & $strike bake $work "$lab/restored" | ConvertFrom-Json -Depth 32
if (!$undo.ok) { throw $undo.error }
foreach ($file in 'before.json','after.json','guide.json','report.json','index.html') {
    $a = (Get-FileHash -LiteralPath "$lab/baseline/$file").Hash
    $b = (Get-FileHash -LiteralPath "$lab/restored/$file").Hash
    if ($a -ne $b) { throw "Undo failed for $file" }
}
```

The edit removes the forward reach of the first sample **that landed**.
Its index can change across saves and rule versions. Every heavy swing
uses the edited sample. Later samples can hit in the same
[attack window](../../docs/bellback.md#sampling-and-arbitration).

## Start with a world checkpoint

The optional save for `init`, `edge` and `aim` accepts a plain expedition
or a [placed recording](../../docs/bellback-world.md). Editing a
placed recording keeps its anchor and starting tick. Each result
rebuilds the clock intervals from the actual edited simulation.
A fight can now be in progress when the original journey had ended.

- `original.json`, `before.json` and `after.json` retain their input format.
- A placed bake also writes `start.json`, a placed checkpoint at
  boundary zero with the new weapon and compiled controls.
- For a placed input, `world.before` describes the source. A bake or
  repair adds `world.after`. The optional `world.world_tick` is the
  event boundary targeted by `edge` or `aim`, or the first hit change
  reported by a bake. All absolute ticks are decimal strings.
- `guide.json` is always a local brief with resolved control times.
  To reschedule cues relative to the new fight and return times,
  use [project weapon](../../docs/expedition-projects.md#apply-a-weapon-edit)
  with the original five inputs.

The [kit exercise](../../viewer/examples/playkit/WORKSHOP.md#change-the-route-outcome-with-a-single-blade-sample)
takes a placed save from Cinder Bend through a fixed-input comparison,
a new guide, a targeted repair and a second guide.

## Read the result

`bake PROJECT NEW_RESULT [SOURCE_DIR]` reads the project and registers
the motion in the result's local `objects` store. The verified
[asset description](../assets/SPACE.md) lives under `assets`. A supplied
source directory replaces `PROJECT/source` for that invocation. It never
changes the project. Choose trusted local paths without symlinks or
parent traversal. Supply stable inputs and an existing parent directory
for a new output. A failure can leave a partial directory. Use another
new name and require success and a complete report before consuming it.

| File | Use |
| --- | --- |
| `before.json` | Replay the full original save. |
| `after.json` | Replay the changed path with the same commands until the source runs out or the edited session ends. |
| `guide.json` | Play the edited mission with its compiled control spans. The agents choose commands afresh outside those spans. Manual inputs live in the recording. |
| `index.html` | Inspect both tracks offline. The lines connect discrete samples. Only the samples are tested. |
| `report.json` | Read the same result as stdout, including the source identity, space, selection, converted points, paths and comparison. |

All commands emit one JSON value. Successful commands exit 0. An error
returns a nonzero exit code and `ok: false`. The comparison covers only
`common_inputs` and reports original and edited state at that boundary.
The entire original, including any unused suffix, must still verify.
The edited recording must replay without the inspection pass.
`finished` includes the mission time limit. Check `stage` for a win.

A check records a tested pair of volumes, even on a miss. Compare
`first_changed_checks` with `first_changed_hits` to distinguish a moved
volume from a changed decision. Both cover **all** attacks. The per-seat
and per-sample counts in `selected_attack` cover only the chosen weapon.
The first 64 accepted hits are listed. `hp_removed` applies the remaining
HP cap in the order of simultaneous strikes. Seats and samples are
zero-based. `input` names the transition and `boundary` the resulting state.

To see the contact on the [native stage](../../docs/bellback-stage.md),
put `taktvale-bellback` on the path. Compare the same absolute boundary.
A named event can move after an edit. Use a fresh output name for each
capture. The two inspection commands also work without a GPU.

```powershell
$frame = $outside.comparison.first_changed_hits.boundary
foreach ($side in 'before','after') {
    $save = Join-Path "$lab/outside" "$side.json"
    $view = taktvale-bellback --save $save inspect $frame | ConvertFrom-Json -Depth 64
    $view.checks
    taktvale-bellback --save $save zones $frame "$lab/$side.png"
}
taktvale-bellback --brief "$lab/outside/guide.json" plan
```

## Choose samples

- `strike.json` uses version 1. The two template UUIDs identify the sample
  light and heavy motions. Keep the UUID across edits and reimports. For
  a separate logical object set `asset` to a new lowercase UUID once.
  Keep the same ID for two candidate edits of that object.
- Set `attack` to `light` or `heavy`. Each entry in `windows` gives a
  positive number of active samples. Use at most eight windows and
  64 samples in total. For example `[9,6]` gives samples 0–8 one shared
  opportunity to hit and 9–14 a second opportunity. Changing the total
  changes the duration and can affect later input admission.
- `first_time` selects the first active point in **payload time units**.
  Each subsequent point must exist exactly 1/60 s later on the source
  clock. Missing times, fractional indices and implicit retiming fail.
  The clip may contain extra poses outside the selection.
- `source/motion.json` is a [version 1 evaluated
  sample](../assets/SPACE.md#check-a-verified-sample).
  `source/settings.json` declares the authored and exported conventions.
  Select a translation-only node in `feet` and a distinct node in `blade`.
  The zero-based `marker` on the blade is the center of the damaging sphere.
  The marker and stance must be within 4096 m per axis of the local origin.
- Subtract the moving feet before quantization. Use the exported front
  transformed into engine space as the forward direction. With default
  −Z front, +X is right. Round each signed component once to the nearest
  grid unit, ties away from zero. These points appear in `measured_units`.
  The combat code later rotates the integer path by the locked aim.
- Apply `offsets` after conversion. For instance
  `{"sample":0,"by":[0,-128,0]}` lowers the first point by 3.125 cm.
  Use at most one edit per sample. The result allows ±4 m sideways and
  0–6 m for height and reach. Reject overflow and out-of-range edits.
  Only the selected path is replaced. Radius, damage, windup, recovery,
  stamina cost and every other mission field stay fixed.

## Export a Blender take

Optional. Start with the restored project above. The [Blender
bridge](blender.py) builds an editable sword proxy from the **original**
weapon path. It gives the grip a pose and places the tip at each recorded
point. This reconstructs a contact path. It does not recover the original
artist's hand animation. The timeline labels show the original windows.
Edit `strike.json` to change their lengths.

```powershell
$bridge = (Resolve-Path 'tools/strikes/blender.py').Path
$flags = @('-b','--factory-startup','--offline-mode','--disable-autoexec','--threads','1','--python-exit-code','1')
blender @flags --python $bridge -- build $work "$lab/rig"
if ($LASTEXITCODE) { throw 'Rig creation failed' }
blender @flags "$lab/rig/strike.blend" --python $bridge -- export "$lab/export"
if ($LASTEXITCODE) { throw 'Export failed' }
$take = & $strike bake $work "$lab/from-blender" "$lab/export" | ConvertFrom-Json -Depth 32
if (!$take.ok -or $take.changed_samples.Count) { throw 'Contact path changed' }
```

Animate the `blade` object or its `tip` socket on a copy, then export
and bake into fresh directories. Keep `feet` upright and unscaled. Use
unit scale one, meters, +Y forward, Z up, 60 fps, and frames 1 through
the last active sample. The bridge evaluates the hierarchy once per
sample. It writes the sword transform as `grip` and the tip as the
`blade` node with marker 0. The pose at frame 1 is also the bind pose.
Track offsets still apply after export. Clear them to isolate the
animated change.

## Scope and checks

This is an offline authoring tool. It links the asset reader and the
portable simulator in a separate executable. An exporter in the player
would pull DCC and authoring choices into a runtime build. A standalone
rewriting script would need its own rule checks. The current route
reuses the [existing journal](../../action/src/frontier/journal.rs) and
keeps the simulation integer-only. It evaluates bounded clips in memory
and stores a verified copy per result. There is no shared derived cache
or live animation retargeting. No performance advantage has been measured.

```sh
cargo test --locked --manifest-path tools/strikes/Cargo.toml
```

The tests exercise the CLI, vertical equality and limits, replays,
different source axes and rates, fractional root movement, invalid
clips and restoration. The contact test reads both saves back through
the expedition's own explanation command. For the automatic repair,
compare legal heights with direct enumeration on synthetic contacts,
bake the proposal, rewind the source and compare replay decisions.
Blender and GPU checks are separate.
