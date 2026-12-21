# Contact and bloom

Use the native [3D client](rendering.md#presentation-options). Pick a new
output directory for each command. Run the same recorded turn while
changing the display option.

```sh
taktvale-3d post-lab screen-test
taktvale-3d --clean hunt capture 62 composite
taktvale-3d --post off --clean hunt capture 62 direct
taktvale-3d --post ao --clean hunt capture 62 visibility
taktvale-3d --post bloom --light night --clean hunt capture 320 lights
taktvale-3d --quality lean --post on hunt demo
```

Full detail enables both effects by default. Lean defaults to off.
Choosing `--post off` at startup skips the extra textures on either tier. F7 cycles
the composite, ambient visibility, isolated bloom and unfiltered colour
if the client reserved the textures. Switching modes keeps those
allocations. Captures and benchmarks record the presentation mode. A
comparison expects the same settings and shader. Compare input histories
directly across different modes.

## Rendering path

1. Draw and resolve four samples of linear scene colour into a 16-bit
   floating-point RGBA target. Alpha encodes how strongly each surface
   receives ambient occlusion. Foliage receives less, emitters receive
   none and markers can opt out of the colour transform.
2. Reconstruct position and the local surface normal from camera depth.
   At half resolution, estimate nearby occlusion from 16 samples with a
   spiral pattern. Fade out beyond 29 m and stop at 45 m. Use the depth
   of the first coverage sample. Limit the influence of unrelated surfaces
   when expanding the result with a depth-weighted 3 by 3 filter.
3. Extract bright colours before tone mapping. Filter horizontally and
   vertically at one quarter and one eighth of the original dimensions.
   Add both contributions in linear space with a stronger response at
   dusk and night. The bright pass only sees visible surfaces. The blur
   can extend over adjacent silhouettes.
4. Tone map the composite and draw the HUD independently. The depth,
   contact, indirect-only and controlled [lighting room](bounce.md) views
   bypass the effects. This is an SDR display path.

Both effects operate on the visible image. Occlusion can change at
screen edges or thin silhouettes. The fixed samples can shimmer during
motion. [World-space indirect lighting](bounce.md) runs independently
and can include surfaces outside the frame.

## Validation

`post-lab` places a box on a floor and a bright tile near a dark wall.
It renders eight images, including a second shot with a movable blocker
between the camera and the tile. Read `post.json` for shader and image
hashes, positions and RGB means over 5 by 5 patches in the captured
8-bit images. The command exits unsuccessfully on a failed check.

- Ambient visibility at the foot of the box must be over nine levels
  darker than the clear floor. The clear floor must exceed 248.
- Isolated glow beside the tile must exceed 12. It must stay below two
  at the distant patch and beside the fully hidden tile.
- In the composite, the contact patch must get darker by more than one
  level and the adjacent halo brighter by more than two.
- The opaque HUD swatch must remain unchanged. The two depth passes
  must match each other, as must the first and last composites.

## Budget

The benchmark reports `post_bytes` separately from the lighting field
and streamed vertices. At 1280 by 720, the additional textures use
39,398,400 bytes of nominal texel storage. The multisampled scene and
resolve use 36,864,000 bytes, ambient visibility and depth 921,600 bytes,
and five bloom targets 1,612,800 bytes. Dimensions round up at each
level. This excludes driver padding, intermediate GPU work, existing
colour and depth attachments and the display surface. Launch with
`--post off` to omit this allocation.

## Local observations

Based on `315c1bd`, all eight screen checks and all eight lighting room
checks passed on a GeForce RTX 4070 Ti with driver 621.47 on Windows
and on Linux with llvmpipe, Mesa 25.2.8 and LLVM 20.1.2. On Windows
the contact and open patches in the visibility view measured 217.72
and 255. Bloom beside the tile went from 92.6 to zero with the blocker.

We captured the encounter at turn 62 with the HUD, isolated occlusion
and the direct path, night bloom at 320, lean dusk at 142 and streamed
dusk at 80. We also captured traversal at 152 and lean night with the
effects enabled at 94. All 54 views repeated exactly per adapter and
passed the [portable limits](lantern-player.md#capture-acceptance-criteria).
The largest mean error was below 0.929 levels and the highest fraction
over 24 levels was below 0.328%. Both maxima came from the isolated
occlusion view. Encounter input files agreed byte for byte.

The release [benchmark](rendering.md#frame-measurement) used three pairs
of 540 measured frames on Windows, alternating which ran first. All six
traces agreed. The median increase within each pair was 0.177–0.300 ms.

| Full detail | Frame p50 in ms | Frame p99 in ms | Worst frame in ms |
| --- | ---: | ---: | ---: |
| Off at startup | 2.029–2.117 | 2.618–3.265 | 4.611 |
| Both effects | 2.241–2.339 | 2.985–3.110 | 4.928 |

A separate 360-frame measurement concurrent with other validation had
one frame over 16.67 ms in each path, peaking at 29.04 ms with effects
off and 24.83 ms with both on. The measurements include a synchronized
wait for GPU completion. They do not predict interactive frame pacing.
