# Repeatable camera shots

Point several cameras at the same recorded instant. Define the eyes
and targets in a small JSON file. The 3D client resolves the positions
from replay, renders with the same shaders as the player and stores a
manifest with each set. No scene editor is required.

## Try it

Use the [native player](lantern-player.md#play-and-record) from a scratch
directory. Choose fresh paths. The first two commands print the bundled
plans. Save the output as UTF-8 without a byte order mark or copy the
[hunt](../viewer/cameras/hunt.json) and [tor](../viewer/cameras/tor.json)
files. In a shell with UTF-8 redirection, run

```sh
taktvale-3d shots hunt > hunt.json
taktvale-3d shots tor > tor.json
taktvale-3d --light dusk hunt shots 142 hunt.json encounter
taktvale-3d --light dusk hunt shots 142 hunt.json repeated --replay encounter/prefix.tvh
taktvale-3d hunt compare encounter repeated
taktvale-3d shots 152 tor.json ridge
```

For the [garden](lotus-crossing.md), use the [Lotus Crossing plan](../viewer/cameras/lotus.json)
with its matching scene. From the viewer directory, run

```sh
taktvale-3d shots lotus > garden.json
taktvale-3d --light dusk shots 112 garden.json bridge scenes/lotus.json
```

Inspect `encounter/shot-watch-colour.png` for a view from the first
fighter toward the enemy. Open `ridge/shot-gate-colour.png` to see the
traveller near the gate. Use `--scene FILE` or `--replay FILE` after
the encounter output path, or append a traversal scene as the last
argument of the traversal command. The tick selects the zero-based
input to apply before taking the shots.

For a [settlement](alder-player.md#inspect-the-fair), save
`taktvale-3d shots camp` and run `taktvale-3d camp shots`. Its count
selects how many inputs have been applied, including zero for the
initial map. A single input can change several builders or advance
the settlement clock by many ticks.

## Find a combat contact

Use the encounter client to scan a small part of a script or recording
without a window, GPU commands or a rendering pass. For a custom script
append `--scene FILE`. The first tick is zero-based. Supply a count from
1 through 120 within the recording. A scan replays the prefix and limits
the JSON response to 512 KiB. Query the next range separately.

```sh
taktvale-3d hunt cues 62 81
taktvale-3d shots impact > impact.json
taktvale-3d --light dusk hunt shots 62 impact.json contact
taktvale-3d hunt cues 62 1 --replay contact/prefix.tvh
taktvale-3d --light dusk hunt shots 62 impact.json check --replay contact/prefix.tvh
taktvale-3d hunt compare contact check
```

The version 1 report contains `frames` in tick order. Each entry lists
available camera anchors for that tick, accepted hits with their original
integer checks, duplicate contacts, evaded contacts, dodge starts and the
defeat flag. The trace covers the history through the last tick returned.
Use the [impact plan](../viewer/cameras/impact.json) or put these names in
either camera endpoint.

| Anchor | Meaning at this tick |
| --- | --- |
| `hit1` through `hit8` | A point inside both contact spheres of an accepted strike, in the recorded order. |
| `blade1` through `blade4` | A fighter's active weapon sample if the swing remains present. |
| `hazard1` through `hazard4` | The enemy's active sample for the selected fighter. Wave bearings depend on that fighter's position. |

The numbers after `hit` are ordinals within a tick. The other numbers
identify seats 0 through 3 with the same convention as `p1` through `p4`.
Anchor coordinates are in metres. For a hit, interpolate between the
weapon and hurt centres by the weapon radius divided by the sum of the
radii. This point describes overlap, which can be inside a visible mesh.
The integer checks remain authoritative. Only requested dynamic anchors
enter the shot manifest. The reader computes them again from replay.
A missing anchor fails before the output directory is created.

For example, the first fighter hits the crown on tick 62. Its next sample
on tick 63 is a duplicate, while the second fighter scores a shell hit on
that same tick. Tick 65 has no `hit1`. Tick 142 has two simultaneous shell
hits. Set the target to `hit2` to follow the second one.

## Set the camera

This plan places the camera relative to the first fighter and tracks
the boss even when the two move apart.

```json
{
  "version": 1,
  "height": 720,
  "markers": false,
  "diagnostics": true,
  "shots": [
    {
      "name": "duel",
      "eye": { "anchor": "p1", "offset": [-5.4, 2.39, 5.6] },
      "target": { "anchor": "boss", "offset": [0, 2.14, 0.6] },
      "fov_y": 44,
      "roll": 0
    }
  ]
}
```

| Scene | Anchors |
| --- | --- |
| All | `origin` is zero in the local render frame. |
| Settlement | `mill` follows the hub. `p1` through `p4`, `node<ID>` and `building<ID>` resolve at ground level. Use decimal IDs, for example `node102` or `building10000`. |
| Traversal | `focus` is the stage focus. `traveller` follows the feet. |
| Encounter | `boss` follows the root, `crown` and `shell` are zone centres. `p1` through `p4` follow the feet of seats 0 through 3. |

- Offsets use world axes in metres, with positive Y up. Keep each
  component within ±256 m. Aim between 0.1 and 300 m away. Avoid
  vertical views whose horizontal direction has length under 0.001
  after normalizing the view vector.
- Set the vertical field of view from 12 to 110 degrees. The optional
  roll rotates the camera basis by up to 180 degrees in either direction.
  The camera respects the authored position even inside a wall. Inspect
  the depth pass or move the eye if another object covers the target.
- Choose 720, 1080 or 1440 pixels high at 16:9. At 1440 the screen
  buffers need four times their 720p storage. The client renders each
  view at the requested resolution. The [geometry budget](mesh-streaming.md)
  still applies and the projected detail request can change with height.
- Supply one to eight distinct names using 1–32 lowercase ASCII letters,
  digits or hyphens. The plan is limited to 16 KiB. Unknown fields fail.
  Output paths come from fixed prefixes, these labels and pass names.
- The HUD stays hidden. Set `markers` to keep the encounter's floor
  guides and warnings. Contact diagnostics always retain them. Set
  `diagnostics` to render contact and depth in addition to colour.
  Place [display options](rendering.md) before the command.

## Compare and reproduce

Start with the `anchors`, `cameras`, `images` and `presentation` fields
in `capture.json`. Change an offset or a lens angle in the plan and
render into a fresh directory. Reuse the saved turn history when
changing the encounter framing. Compare two runs of the same plan with
`compare` or `hunt compare`. Use `--portable` immediately after
`compare` for a different binary or adapter.

Standard captures keep manifest version 1. Authored shots use version 2
with the plan under `director`, the resolved anchors and actual image
size. Both comparators reconstruct the scene or encounter, check the
replayed anchors and lenses, require the same plan, shaders and
presentation, then verify the bounded PNG files and pixel digests.
The [portable thresholds](lantern-player.md#capture-acceptance-criteria)
are unchanged. Image checks apply to the requested passes. The original
`capture` commands remain the fixed suites for acceptance testing.

## Local validation

On the implementation based on `35f668e`, Windows Vulkan on an RTX
4070 Ti (621.47) and Linux Vulkan on llvmpipe (Mesa 25.2.8, LLVM 20.1.2)
rendered six custom sets. They covered both scenes at each resolution,
including streamed geometry, replay from the saved commands, markers,
depth and contact. The 26 custom images and 15 standard images repeated
exactly per adapter. All 41 cross-adapter comparisons passed, with mean
error below 0.505 levels and under 0.015% of pixels over the 24-level
threshold. Encounter prefixes matched byte for byte. Negative controls
rejected altered anchors, lens transforms, dimensions, names, shader
digests, substituted images, oversized plans and existing destinations.
