# Play, edit and film a placed expedition

Use `taktvale-bellback --save` with a [world checkpoint](world-checkpoint.md).
The same file works on the [party host](placed-hosts.md) and in the
[Windows player](bellback-stage.md). A plain expedition stays plain.
No placement is inferred from the camera or the name of a file.

## Follow a save from the server

These PowerShell 7 examples assume fresh output paths and the three
release binaries on the path. Build `taktvale` and `taktvale-party` from
`action`, then `taktvale-bellback` from `viewer/bellback`. Copy the JSON files
from `viewer/bellback/examples`, including [the trail scene](../viewer/bellback/examples/trail.json),
into the working directory.
The headless commands work on Windows and Linux. Capture images on a
Windows x64 machine with Direct3D 12.

```powershell
$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
$seed = taktvale --read-only frontier world checkpoint --sample | ConvertFrom-Json
$seed.world_save | ConvertTo-Json -Depth 100 -Compress |
    Out-File -LiteralPath Seed.json -Encoding utf8NoBOM -NoClobber
taktvale-party frontier create River --resume Seed.json
taktvale-party frontier advance River 901
taktvale-party frontier export River Gate.json
taktvale-bellback --save Gate.json --scene trail.json play MyReturn.json
```

The trail resumes at the last boundary of an unfinished expedition. A
finished trail starts again at zero. Without the trail scene, the player
selects the court. Use a recording that has already reached it. To
photograph the complete route under the guide's commands, finish a
separate copy of the gate checkpoint.

```powershell
$run = Get-Content -Raw -LiteralPath Gate.json |
    taktvale --read-only frontier world resume | ConvertFrom-Json
$run.world_save | ConvertTo-Json -Depth 100 -Compress |
    Out-File -LiteralPath Return.json -Encoding utf8NoBOM -NoClobber
taktvale-bellback --save Return.json --scene trail.json inspect first-hit
taktvale-bellback --save Return.json --scene trail.json album Story
taktvale-bellback --save Return.json --scene trail.json clip strike.json Contact
taktvale-bellback clip-check Contact
```

For this rules 2 sample the first hit is local boundary 965 and world
tick `"9007199254741955"`. The last boundary is 3518. The album and
clip include the full checkpoint in `save.json`. A Linux checkout can
check the copied clip, including the schedule and the bytes of the frames.

## Rehearse an edit with four seats

For the short [Cold Signal](bellback-stage.md#make-a-take) campaign,
place the original expedition save using the same origin and first tick.
The `branch` and `diff` commands work without a GPU. Run the unmodified
pickup plan to write a fresh local save before placing it.

```powershell
taktvale-bellback --scene trail.json branch gather.json Cold.json
$short = @{
    anchor = $seed.world_save.anchor
    first_tick = $seed.world_save.first_tick
    expedition = (Get-Content -Raw -LiteralPath Cold.json | ConvertFrom-Json)
}
$trip = $short | ConvertTo-Json -Depth 100 -Compress |
    taktvale --read-only frontier world checkpoint | ConvertFrom-Json
$trip.world_save | ConvertTo-Json -Depth 100 -Compress |
    Out-File -LiteralPath Full.json -Encoding utf8NoBOM -NoClobber
taktvale-bellback --save Full.json --scene trail.json entry Start.json
taktvale-bellback --save Full.json --scene trail.json diff gather.json harvest.json
taktvale-bellback --save Full.json --scene trail.json branch harvest.json Later.json
taktvale-bellback --save Full.json evade 1020 3 Escape
```

The first edited input is 136. Seat 1 picks up timber while seat 0 waits.
Forging moves from boundary 378 to 402. Both parties deliver at 1624.
In the separate evasion study, the original checkpoint and the shorter
branch under `Escape` retain their placement.

Use a free port on a trusted machine. Start the first command and wait
for the listening event, then start the others in separate terminals.

```sh
taktvale-bellback --save Full.json --scene trail.json host 4259 4 Lead.json --orders harvest.json --fast
taktvale-bellback --save Full.json --scene trail.json join 4259 1 Blue.json --guide
taktvale-party frontier bot 4259 2 --record Green.json --resume Start.json
taktvale-bellback --save Full.json --scene trail.json join 4259 3 Violet.json --guide
```

Compare the four files to `Later.json`. All five should match byte for
byte, including the new digest and world tick `"9007199254742614"`.
Use `taktvale-party frontier serve` with a private writer directory when
the host needs a [durable log](emberford-recovery.md).

## Read the clocks

- Inputs, camera keys, shot boundaries, plan offsets and `--until`
  stay on the local expedition clock. Use `world_tick` on a selected
  frame for its absolute boundary. Keep it as a decimal string.
- A `world` summary describes the recording that accompanies the result.
  In a shot this can end later than the frame being shown. In a branch
  report it describes the edited save. In an evasion report it describes
  the original, with the new checkpoint under `save`.
- A complete world checkpoint binds the origin, first tick, clock
  intervals and local expedition. A party verifies the same placement
  on admission. The player stops before a step that would exceed the
  world clock. If automatic travel home in solo court play reaches this
  limit, the output retains the last valid checkpoint and the command
  reports the error. A plain save still has no `world` field.
- This mapping locates the expedition and times its events. The
  rendered valley and court remain bounded local scenes. Camera, wind
  and animation use local time, so placing the same run far from the
  origin leaves the shot unchanged.
