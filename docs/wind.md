# Shared wind

One local field drives the plants, flags and clothing in a view. The
[view library](../viewer/presentation/src/wind.rs) owns the field. The
character rig reads velocity on the CPU. Vertex shaders read the same
quantized field for scenery and shadows. These are weighted deformations.
They do not simulate individual strands, cloth contacts or fluid dynamics.
They have no role in movement, hit detection, damage, world persistence or
network traffic.

## Choose the weather

Put the option before the command of the [settlement player](alder-player.md).

```powershell
taktvale-alder --wind gale --light dusk play --hearthstead
taktvale-alder --wind coast.json play --hearthstead
```

`breeze` is the default. `gale` changes direction and strengthens
the gusts. `combat` removes the weather and preserves local sources.
`calm` silences both. A UTF-8 JSON file can replace a preset.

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

## Long-running worlds

`refresh_tick` keeps an integer key. Through tick 1000000 it uses the
short-scene formulas. Later ticks reduce the wave phases before converting
to single precision, so neighboring ticks stay distinct. `refresh_world`
takes a 64-bit tick and a [world position](world-conventions.md#addressing-and-precision)
in 1/4096 m with each coordinate in `[-2^49, 2^49)`.

* The horizontal 47 m waves repeat on the lattice every 188 cells.
  For time and vertical phase, quantize the rate in turns per step and
  multiply by the integer tick or signed cell modulo 2⁶⁴. Convert the
  bounded phase to radians. It carries no cross-device promise for
  floating trigonometry.
* The library test moves the anchor by one cell along each axis and
  compares all 6727 overlapping voxels at ticks near 2³², 2⁵³ and 2⁶⁴.

## Memory and sampling

The 32 by 8 by 32 centres are 1.25 m apart. The lattice follows the scene
focus in whole cells. Each four-byte signed normalized texel encodes
XYZ velocity saturated at 16 m/s per component and a ripple signal.
One copy is 32 KiB. A change in clock, footprint, recipe or local
sources can upload 32 KiB once before drawing. Trilinear samples clamp to
the outer centres. Wind does not propagate between distant regions.
