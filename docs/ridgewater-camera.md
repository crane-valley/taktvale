# A camera for received Ridgewater views

Pick a traveler and an animal. Keep the observation, change the lens or the
time of the shot and retake it without a server, an editor or a full replay.
The [field camera](../viewer/ridgewater/src/main.rs) reads the interest set the traveler
received, including any replacement for a lost baseline.
On Windows x64, use [captures](device-lifetime.md#group-independent-captures)
to run several `shoot`, `photo` or `preview` commands with one live device.

The command-line tool can also make a reference recording from the original
route. This is useful for preparing shots before a trip and for comparing
what the host sent. Reference and received files carry different provenance.

Use the [Ridgewater field kit](ridgewater-kit.md) to start with an
assignment such as finding the same animal resting, walking and fleeing.
The kit includes a recording and a complete camera plan. The
[viewfinder](ridgewater-viewfinder.md) lets you choose the moments and
replay your controls.

## Make a field report

Run these commands from the project root in PowerShell 7. Use a new output
location for each trip. Windows x64 photography uses the [native stage](native-stage.md)
and requires a suitable D3D12 device. Install the [build tools](direct-forest.md)
for a source build. Linux can prepare, inspect and verify the same inputs
without a GPU.

```powershell
$Project = 'viewer/ridgewater/Cargo.toml'
cargo build --locked --release --manifest-path $Project
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'viewer/ridgewater/target' }
$Camera = (Resolve-Path (Join-Path $Target 'release/taktvale-ridgewater.exe')).Path
$Plan = 'action/examples/ridgewater.json'
& $Camera reference $Plan 0 0 205 sample.rwv
& $Camera inspect sample.rwv
& $Camera scout sample.rwv 108
& $Camera track sample.rwv 2148008960 '0,12,36,108,138,205' |
    Out-File -Encoding utf8NoBOM -NoClobber dusk.json
& $Camera check sample.rwv dusk.json
& $Camera photo sample.rwv dusk.json Album
```

Open `Album/index.html` or `Album/REPORT.md` to see the hart at rest, walking and then fleeing.
The album includes the original observation, a normalized camera plan,
PNG files, a local contact sheet and a manifest. A complete run writes `manifest.json` last.
On a failed write or capture, keep the incomplete directory for diagnosis
and use a fresh path on retry. No files are overwritten.

For a real local capture, use `--record field.rwv` in the
[observer exercise](wildlife-observers.md#find-a-hart-and-recover-its-trail).
The camera does not need access to the host's directory. Run the following
beside the two observations and the camera plan.

```powershell
$Live = & $Camera verify field.rwv | ConvertFrom-Json
$Guide = & $Camera inspect sample.rwv | ConvertFrom-Json
if (!$Live.verified_against_plan -or $Live.record.source -cne 'received' -or
    $Live.record.history_sha256 -cne $Guide.record.history_sha256) {
    throw 'Different view sequence'
}
& $Camera photo field.rwv dusk.json Field
```

The full view at 12 replaces a discarded delta in this exercise. The reference
uses a delta there. The two files have different totals and byte digests.
Their confirmed view histories match, so the same camera plan fits both.

## Retake a single moment

Edit the fourth shot to show more of the bank. The following also works
with a copy of the album and no separate route file.

```powershell
$Edit = Get-Content -Raw Album/camera.json | ConvertFrom-Json
$Edit.cues = @($Edit.cues[3])
$Edit.cues[0].fov_y = 48
$Edit | ConvertTo-Json -Depth 12 | Out-File -Encoding utf8NoBOM -NoClobber wide.json
& $Camera check Album/route.rwv wide.json
& $Camera photo Album/route.rwv wide.json Wide
$Before = (Get-Content -Raw Album/manifest.json | ConvertFrom-Json).frames[3]
$After = (Get-Content -Raw Wide/manifest.json | ConvertFrom-Json).frames[0]
if ($Before.tick -ne $After.tick -or
    ($Before.subject | ConvertTo-Json) -cne ($After.subject | ConvertTo-Json) -or
    $Before.rgba_sha256 -ceq $After.rgba_sha256) { throw 'Check the retake' }
```

For a full comparison, run `& $Camera compare Album Wide`. It checks the
recordings, geometry reports and decoded images first. Look for one matching
shot, from view four to view one, and a single `fov_y` change. The
[assignment guide](ridgewater-kit.md#read-the-evidence) describes what
the tool can establish.

Keep the subject ID and tick to compare a costume, light or camera edit.
Use `inspect` to find available boundaries and `scout` to find subjects
within 37 metres of the recorded traveler. A missing time or subject fails
explicitly. The camera never guesses a missing pose. Use `track` for one
to eight strictly increasing times. It ranks candidate views against
terrain, nearby trees, other actors, the subject heading and the previous
direction. This is a starting point. Check the real picture for occlusion
by terrain details, foliage or structures.

## Camera contract

The UTF-8 JSON file has a limit of 16 KiB. Keep `version: 1` and
`history_sha256` from the generated plan. The history binds every view
to its plan, traveler and time. It is insensitive to how many delta frames
needed recovery.

| Field | Meaning |
| --- | --- |
| `size`, `samples`, `shadow_size` | 16:9 at 720, 1080, 1440 or 2160 lines. One or four samples and a 1024 or 2048 square sun map. |
| `cues` | One to eight ordered views. Repeat a tick for two angles of the same action. Each cue carries `tick`, `subject`, `eye_m`, `aim_m` and `fov_y`. |
| `eye_m`, `aim_m` | Offsets from the subject's feet in world axes, in metres. The eye is 0.5–18 m away and above water and terrain. Aim within 4 m. Keep more than 0.4 m between the two points and avoid a vertical camera. |
| `fov_y` | Vertical angle in degrees, 12 through 100. |
| `lighting` | Direction toward the sun with a positive vertical component of at least 0.08, direct RGB (0–8), sky and ground RGB (0–2), mist RGB (0–1) and fog density (0.00009–0.0015). |
| `wind` | The shared [weather profile](wind.md) used to pose the traveler. The static district does not animate its grass or trees. |

`check` computes the camera, local meshes, rig batches and wind without
a graphics device. In `framing`, the foot and approximate body center use
normalized image coordinates from the upper left. A point outside the
depth range is null. `inside` tests the body center against the rectangle.
It cannot tell whether another surface covers the subject.

The native camera shares terrain heights, distant mountains, landmarks,
wildlife poses and the traveler rig with existing clients. Positions use
an integer difference from a 20 m district grid before conversion to
metres. The grid aligns with the 1.25 m wind field. The renderer reuses
one static district between successive shots there. It limits the world
to three million vertices. Trees, wildflowers, river reflections and
lighting use a separate valley look. Water reflects a procedural sky
and hills. Ground shading uses up to sixteen nearby contacts. These are
visual approximations. This mode does not duplicate the streaming trail's
render passes or guarantee matching pixels across devices.

## What to verify

- `inspect` decodes and checks the recorded stream. `verify` additionally
  starts the simulation at zero and compares the complete sampled view at
  each recorded boundary. It reports the first mismatch. Neither validates
  the identity of a server or verifies its storage. Compare an independently
  retained tip and the host's own save check when provenance matters.
- `photo` uses the stored poses. It runs no simulation. Add `--debug` on a
  machine with the D3D12 debug layer to fail the capture on warnings.
  The manifest distinguishes PNG bytes from decoded RGBA bytes and records
  the executable, shader identity, device, chart origins and per-shot GPU
  intervals. These synchronous captures exclude presentation.
- Share a recording only when the entire plan can be shared. It contains
  the original routes of all travelers as well as the observed states.
  The file cannot resume a game or reveal what was between samples.

## Recording format

`RWV1` starts with those four ASCII bytes, a little-endian u32 metadata
length, and canonical compact UTF-8 JSON. The header contains the plan,
slot, start, stop, the confirmed history digest and either the two
publication tips or null. Each accepted [RWA1](wildlife-observers.md#protocol-and-limits)
packet follows a little-endian u16 length. A final SHA-256 covers all
preceding bytes. This detects corruption. Anyone able to replace the file
can also replace the digest.

Take the starting boundary, every sixth tick relative to it and the exact
end. The first and every sixtieth tick relative to the start are full views.
Other times can be full or delta. At most 3,600 ticks, 601 views and
6,326,705 bytes fit in a file. A failed reception never publishes a recording.
A local storage error after the final notice can still leave a committed host
save and a partial or missing local file. Check the host before retrying.
