# Emberford player

Play [Emberford](emberford.md) in a window on Windows x64. The window reads
the same missions and saves as the action CLI, so an agent and a player can
exchange a file and look at the same tick.

![Four travelers face the guardian in its den](screenshots/emberford.jpg)

## Play the sample

Use the [pinned Rust toolchain](development.md) and an installed Windows SDK,
whose shader compiler the build finds. From the repository root in PowerShell,
run the following commands.

```powershell
$m = 'viewer/emberford/Cargo.toml'
cargo build --locked --release --manifest-path $m
$target = (cargo metadata --locked --no-deps --format-version 1 --manifest-path $m | ConvertFrom-Json).target_directory
$ember = Join-Path $target 'release/taktvale-emberford.exe'
& $ember play
```

You control the first traveler. The others follow their script. Follow the
yellow marker to timber, stone and berries, use the forge and the hearth, then
wait at the den for the party. Press **G** to let the guide take over and **G**
again to take the traveler back.

| Control | Action |
| --- | --- |
| WASD or arrows | Walk relative to the view. |
| E or left click | Gather, forge, light the hearth, enter the den or deliver the seal. |
| Q | Eat a berry for warmth. |
| J or left click, K | Light or heavy attack in the den. Hold the key to repeat. |
| Left Shift, Space | Dodge, jump in the den. |
| L | Lock the view on the guardian. Turning the view releases it. |
| Right drag, wheel, C | Orbit, change distance, switch to the map view. |
| G | Hand the traveler to the guide or take it back. |
| P, period | Pause or resume, step one tick in a paused trip. |
| 1 to 4 | Follow another traveler in a demo or a replay. |
| F1, F2, F3 | Hide the HUD, show depth, show combat contacts. |
| F4 | Open [settings](player-services.md) for keys, pads, sound, language and display. |
| F5, F6, F11 | Change the sun, toggle the fill lights, cycle the frame limit. |
| Esc | Leave. A recording is written now. |

## Commands

| Command | Result |
| --- | --- |
| `play [MISSION]` | Control a traveler from the start. |
| `demo [MISSION]` | Watch the scripted trip. |
| `record NEW_SAVE [MISSION]` | Play and write the inputs when you leave. |
| `resume SAVE NEW_SAVE` | Take over at the end of an unfinished save. The new file has the whole trip. |
| `replay SAVE` | Watch a save. |
| `host PORT SEATS [OPTIONS]`, `join PORT SLOT [OPTIONS]` | [Play with others on this computer](emberford-party.md#play-with-a-local-host). |
| `capture TICK NEW_DIR [MISSION]`, `capture TICK NEW_DIR --replay SAVE` | Write four PNG files and `capture.json`. |
| `smoke [MISSION]` | Show nine frames in a window and exit. |

Add `--slot 0` to `--slot 3` after the command to choose a traveler. Place the
display options before it: `--light day|dusk|night`, `--wind calm|breeze|gale|combat`
or a weather file, `--clean`, `--lean`, `--fps 1` to `--fps 240` or
`--fps unlimited`. `--debug` turns on the checks of Direct3D 12 and needs
Windows Graphics Tools. An existing file is never replaced.

```powershell
& $ember record trip.json
& $ember --light dusk capture 965 first-hit --replay trip.json
Get-Content -Raw trip.json | taktvale frontier resume
```

A capture has the view of the player, the same view with the contacts of the
last attack, its depth and the map view. `capture.json` has the cameras, the
report of the run with its state and trace digests, the adapter and the digest
of the shaders. In the sample, boundary 965 follows input 964, the first hit.
[Inspect the same input](emberford.md#check-a-contact-and-resume-in-another-process)
with the CLI to see its attack window and damage.

## How it is drawn

The window, the menu, the sound and the renderer come from the
[shared player](../viewer/player), which [Alder Reach](alder-player.md) uses
too. [ADR 0009](adr/0009-share-the-player-between-two-games.md) describes the
split. Emberford adds its valley, its sites, the guardian, the fight and its
words.

- The valley is made on the CPU in two kinds of [pages](../viewer/emberford/src/client/chart/stream.rs):
  ground of 32 m and plants of 16 m. The pages around the party stay on the
  GPU. A page that comes into range is made between two frames.
- The height of the ground follows the same triangles as the rules. Trees,
  tents, animals and other travelers do not block a traveler. Only the solid
  props of the mission do.
- The view cuts away what stands between the camera and the traveler. Capture
  pictures do the same, so a tree near the camera can look thin.
- The fight has its own clock. The valley stands still until the party returns.

## Checks

```powershell
cargo test --release --locked --manifest-path $m
& $ember --debug --lean smoke
```

The tests replay the sample to its end at tick 3,518 with the digests of the
rules, follow a party from a late join to the end and check that every page
contains its own geometry.
