# Shared wind and attack wakes

One local field drives the grass, tree crowns, pennants, mantle, hat
ornaments and hair in a view. The character rig reads velocity on the
CPU. Vertex shaders read the same quantized field for scenery, including
shadow and reflection passes. These are weighted deformations. They do
not simulate individual strands, cloth contacts or fluid dynamics.

## Edit and inspect

Use [the native renderer](rendering.md). Put the presentation options
before the command. No editor, game server or graphics adapter is
required to print a profile, sample a point or inspect a recorded wake.

```sh
taktvale-3d wind profile > coast.json
taktvale-3d --wind coast.json wind probe 120 -2.5 1.4 0
taktvale-3d --wind combat frontier gusts 964
taktvale-3d --wind combat frontier gusts-save session.json 964
taktvale-3d --wind coast.json wind check
taktvale-3d --wind gale --light dusk wind study new-study
taktvale-3d --wind gale --light dusk wind frames 150 new-frames
taktvale-3d --wind coast.json --clean frontier frame 964 new-shot
```

`breeze` is the default. `gale` changes direction and strengthens
the gusts. `combat` removes the weather and preserves local attacks.
`calm` silences both. A file can replace a preset. The default file is
UTF-8 JSON. Keep each property on its own line to review a tuning
change. No generated buffers or machine paths belong in this file.

```json
{
  "version": 1,
  "velocity_xz": [
    2.36,
    0.91
  ],
  "gust_mps": 2.4,
  "turbulence": 0.58,
  "attack_gain": 1.0,
  "seed": 12783
}
```

Use metres per second for base velocity and a nonnegative gust
amplitude. The base magnitude plus amplitude must be at most 15.
Use turbulence in [0, 1], attack gain in [0, 2] and a 32-bit unsigned
seed. Profiles have a 4,096-byte limit and reject unknown fields.

The study keeps the body pose fixed and takes six pictures from three
cameras. The sequence writes 1 to 360 numbered PNGs at 30 frames per
second, two logical ticks apart. Use a new directory for each run.
`study.json` includes the cameras, wind, adapter and pixel digests.
The scene clock also drives lighting and water. For a controlled
comparison, keep the tick, lens and light fixed and change only wind.

## What a hit changes

The first sample strike lands on input 963 in
[Emberford](emberford.md). Inspect boundary 964, after that input.
`gusts` runs the supplied mission or the default expedition.
`gusts-save` verifies a save and follows only its accepted inputs.
The JSON contains the state and trace, active sources in scene metres,
a checksum of all four channels and velocity at chest height for each
traveler. A quiet field reports a cached tick of zero. The outer
boundary always identifies the actual replay position.

* A moving blade leaves a directional wake for up to six ticks. A
  missed swing can still bend plants. A confirmed contact adds an
  expanding pulse for fourteen ticks.
* The guardian sweep follows its moving hazard. A crash reaches the
  ground during the active interval and sends a radial front outward
  while the cast lasts. A ripple follows the hazard radius.
* Local sources add to the weather before quantization. They fall off
  with height and distance and fade at the outer horizontal cells.
  Turning the camera or changing the number of drawn frames cannot
  accumulate a second copy of a wake.

These effects have no role in movement, hit detection, damage, world
persistence or network traffic. Save the presentation recipe alongside
a shot plan to reproduce a particular look.

## Memory and sampling

Each renderer owns one CPU lattice and one sampled 3D texture. The
32 by 8 by 32 centres are 1.25 m apart. The lattice follows the scene
focus in whole cells. Each four-byte signed normalized texel encodes
XYZ velocity saturated at 16 m/s per component and a ripple signal.
One copy is 32 KiB. A change in clock, footprint, recipe or local
sources can upload 32 KiB once before drawing. At 60 distinct updates
per second the payload is 1.875 MiB/s. Reusing a field needs no
upload. This excludes driver staging, allocation alignment and
sampler state. Shared physical pages on unified memory are unverified.

The lattice samples weather as a function of position and logical
time. Trilinear samples clamp to the outer centres. Far trees reuse
edge weather. Wind does not propagate between distant world regions.
`wind check` compares CPU interpolation and hardware samples at 4,940
positions, including signed coordinates, boundaries, clamped points
and local sources. It also checks that a repeated update skips the
upload. The tolerance is 0.28 m/s per component and 0.021 for ripple.

Windows Vulkan on an RTX 4070 Ti and Linux software Vulkan each tested
the four presets and a round trip of the gale profile. Maximum velocity
error per component stayed below 0.063 m/s and 0.00001 m/s respectively.
The two CPU grids agreed byte for byte for each recipe at boundary 964.
All recipes kept the same game digest. Floating-point visual effects
have no general cross-device identity guarantee.
