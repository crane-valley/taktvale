# Play Bellback at Reed Hollow

For a [Direct3D 12 replay of the Emberford encounter](bellback-stage.md),
use the separate lake court kit.

Build the [native 3D player](lantern-player.md#play-and-record) once from
`viewer` with a Vulkan driver. Run it in a directory where you can create
files. All examples assume the binary is on your path.

```sh
taktvale-3d hunt
taktvale-3d hunt demo
taktvale-3d hunt --seat 1 --record second.tvh
taktvale-3d hunt replay second.tvh
taktvale-3d study bellback guardian-study
```

The [presentation options](rendering.md#presentation-options) apply to live
play, replays, captures and the offscreen timing run.

Close the distance with W. Hold J for short cuts or K for the slower
two-window attack. Watch the amber area and charge bar. Step away or
press Shift as the sweep reaches you. Jump over the expanding wave. The
moving light on the crest marks the crown. It drops within reach during
recovery. Each participant who lands a hit shares the reward.

The eyes and crest switch from jade to amber during preparation and red
during the active hit window. The head turns for a sweep, the front legs
rise for a crash and the bell rocks for a ripple. Keep using the ground
markers and contact view for range. The [character study](character-art.md#bellback)
provides four local views with no fight in progress.

Each fighter leaves a narrow trail along up to six recorded blade
positions. The trail never connects two attack windows. A confirmed
strike adds a short spark burst from inside the two overlapping spheres.
A light can follow the impact for six ticks, subject to the moving light
budget. A rejected overlap emits no new burst. The same replay rebuilds
the trails and lamps on resume. Contact mode omits the fighter trails
and sparks. A white cross marks each accepted contact for a single tick.
Orange and blue segments connect it to the attack and target centres.

Follow the chevrons to read sweep direction. The bright edge follows the
current attack sample. The descending lantern marks a crash. A ring of
spikes marks the moving wave. The painted guides are cues, and the 3D
contact spheres determine damage. Use the [contact scan](cameras.md#find-a-combat-contact)
to pick an angle around a specific hit from an input recording.

A local run controls the first of four fighters by default. The other
three use the [script and controllers](bellback.md). Append `--scene FILE`
to start a new encounter from edited JSON. The sample includes a scheduled
absence for the third fighter on ticks 520 through 643. To keep that player
in the fight, set `offline` to an empty array in a copy. Changing the scene
changes its identity. A recording includes its own scene.

| Input | Result |
| --- | --- |
| WASD or arrows | Move relative to the orbit camera. In fixed view W moves towards negative Z. |
| J or left click, K | Light or heavy attack. Hold to repeat when ready. |
| Space, Shift | Jump, dodge. The amber bar tracks stamina. |
| C, F | Cycle orbit, fixed and free views. Refocus on the opponent. |
| Right drag, mouse wheel, Q and E | Turn, zoom, turn with keys. In free view, fly with WASD and change height with Q and E. |
| F1, F2, F3 | Colour, depth, attack samples and collision shapes. |
| H, Esc | Cycle hints and HUD visibility, exit. |
| 1 through 4 | Select a local fighter or watch another viewpoint in a replay. Command-line slots are zero-based. |
| P, R | Restart playback, start a fresh local take. R discards the current take. |
| Tab, N | Pause locally, advance one tick while paused. |

Local time pauses on focus loss. A live party continues with released
controls. Local pause, reset, replay and seat switching are disabled in a
party. The overlay reports the last displayed tick, starting at zero.
Attack trails, the camera, damage numbers and interpolated art have no
authority over combat. Use the contact samples for the exact hit geometry.

## Host and join

Start each command in a separate terminal on **one trusted machine**.
The first number is a loopback TCP port. The host reserves slot 0. Its
second argument is the total number of human seats, two through four.
A guest supplies their slot. Every process must agree on the same scene.
Use different output files.

```sh
taktvale-3d hunt host 4242 2 --record host.tvh
taktvale-3d hunt join 4242 1 --record guest.tvh
```

For a dedicated authority run
`taktvale-party serve 4242 2 new-directory` and join slots 0 and 1.
Keep the host open. A guest may leave and rejoin with a fresh process on
the same slot. A new connection receives the missing prefix and checks it
before sending input. The [party protocol](party.md) is an experiment with
trusted processes. It offers no identity checks, relay or remote play.

The network thread advances independently of rendering. The display
replays committed orders in order and compares its transcript at regular
boundaries, after catch-up and on completion. A failed connection is
reported as closed. Exit saves the displayed prefix to a new file if
`--record` was requested and at least one turn was displayed. To compare
full histories, wait for SYNCED on each window. Quitting early may omit
committed turns that have not yet reached the display.

For automated presentation tests, append `--autoplay` to host and join
commands. It drives that seat with its scripted controller, presents to
a hidden native window with a 30 Hz upper limit and exits after the final
check. Run `taktvale-3d hunt smoke` for a shorter independent surface test.

## Diagnose and branch a recording

```sh
taktvale-3d hunt capture 86 group
taktvale-3d hunt capture 86 repeated --replay group/prefix.tvh
taktvale-3d hunt compare group repeated
taktvale-party replay group/prefix.tvh 86
taktvale-3d hunt resume group/prefix.tvh --record another.tvh
```

`capture` creates a new directory with six PNGs, a checked turn history
through the selected tick and a manifest with scene and transcript hashes,
the submitted orders, state on both sides of the tick, events, camera
transforms, adapter, shader and executable fingerprints. Use `--seat N`
to change the view. At tick 86 slot 0 hits the crown for 42 and slot 3
hits the shell for 21. Earlier damage numbers float briefly after each hit.
The replay command shows the exact hit windows and rejected probes.
`resume` starts local control on tick 87, retaining the preceding turns.
It requires a nonempty, incomplete recording.

`compare` replays both prefixes and checks the manifests, PNG contents,
camera transforms, seat and event history before comparing images. Use
`hunt compare --portable DIR DIR` for different builds or adapters. The
[existing image thresholds](lantern-player.md) apply. Matching pixels alone
cannot establish a matching encounter.

## Local checks

These historical checks use rules 1. The current [movement fixture](bellback-collision.md) uses rules 2.

Four separate native player processes on each of Windows x64 and Linux
x86-64 ran the sample to 3,600 turns with hidden presentation. All eight
files matched byte for byte, including the 124 missed turns, ten simultaneous
hit ticks, the defeat on tick 2,620 and one award per seat. SHA-256 was
`e4b6c362ebb1100ab7006c99ab392b8291e81aab7546a8057176516c82c32c89`.
Linux software rendering presented fewer frames. These checks establish
simulation agreement, with no real-time rendering guarantee.

Five captures at ticks 62, 118 (seat 3), 142, 150 and 2,620 agreed with
independent command-line replays on both states, orders, events and trace.
The 30 portable image pairs passed with a worst mean absolute RGB channel
error of 0.123 or less on a 0 to 255 scale. At most 0.013% of pixels in
any pair had a channel error above 24. Windows used a GeForce RTX 4070 Ti
with driver 621.47 and Linux used llvmpipe with Mesa 25.2.8. A repeat of tick 142 on each
adapter had zero RGB error. Different ticks were rejected. The nine
Lantern Tor views at tick 134 retained zero RGB error on the Windows
adapter after the shared window code changed.
