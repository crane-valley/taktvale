# Rendering goals

Make dense, legible 3D scenes playable on the client. Keep presentation
independent of integer rules, collision, server state and replay. A change
in camera, lighting quality or available graphics memory must leave the
same recorded input history playable. A headless host needs no GPU or
content creation tools.

[Fir Creek](fir-creek.md) is an optional naturalistic forest for close
inspection and walking. It shares the Vulkan device path, wind volume,
particle simulation and image tools. Its terrain, material library,
lighting passes and camera controls are specific to that scene.

## Windows client direction

Develop a thin Rust RHI over Direct3D 12 for Windows x64. The
[comparison protocol](windows-renderer.md) keeps the current Vulkan
renderer as a reference, adds the same wgpu version on DX12 and then
compares a direct implementation. Record the actual adapter and
features for each path. Test offline capture and interactive presentation
separately. The [Alder Reach stage](alder-direct.md#rendering-and-limits)
uses resident terrain and the shared wind field. The sections below
describe the reference renderer.

## Art and lighting

- Give the sky, clouds, distant ridges, water and atmospheric haze a shared
  horizon and sun direction. Use local terrain, cliffs, paths and plants
  to show scale and lead the player to traversable routes.
- Preserve a readable silhouette in motion. Articulate characters from the
  recorded poses. Check weapon paths and boss tells against contact views.
- Test directional light, contact shadows, local emitters and dynamic
  diffuse indirect light separately. Move a light and an occluder in a
  controlled scene. Compare direct-only and indirect contributions and
  check for leaks, stale lighting and unstable exposure.
- Use original content and documented, reproducible asset imports. Keep
  production tools out of the runtime and its verification suite.

## Streamed geometry

Give each region a coarse representation that is always available while
the region is resident. Split detail into bounded pages, select detail by
projected error and fetch only what the camera needs. Keep coarse coverage
until replacement data is ready. Define ownership of shared edges so that
a residency change cannot open a crack.

Record page requests, transferred bytes, active and peak memory, evictions,
fallbacks, visible triangles and frame times along the same camera path.
Exercise a cold start, fast turns, jumps, repeated visits, missing pages
and a restricted budget. Reducing the budget must leave a navigable scene.
Measure streaming, shading and indirect light independently.

## Review

Run the same scene with both graphics tiers and a fixed time and camera.
Compare logical state and command bytes first. Independently check colour,
depth, contact and lighting captures on each recorded adapter. Retain
diagnostic frames with local run artifacts. Use the player guides to
reproduce captures. Evaluate scene composition and motion separately from
numerical agreement and keep screenshots out of automatic publication.

## Presentation options

Build the [native player](lantern-player.md#play-and-record) once for the
traversal rooms, the [cooperative encounter](bellback-player.md) and the
[settlement](alder-player.md). The [native play kit](play-kit.md)
includes all four scenes and their camera plans.
Put display options before the command. Capture directories must be new.

```sh
taktvale-3d --light day play
taktvale-3d --light dusk hunt demo
taktvale-3d --light night --quality lean hunt
taktvale-3d --clean --light dusk hunt capture 62 dusk
taktvale-3d --light day --quality full hunt benchmark 180
```

The default is daylight, full detail and a visible HUD. The clean option
hides the HUD, including status and prompts. In-world attack markers and
contact geometry remain available. Captures record the display settings.
Comparisons require matching settings even with `--portable`. Compare the
recorded inputs or traces separately when evaluating changes in lighting.

Use [camera plans](cameras.md) to frame one recorded turn from multiple
positions at 720p, 1080p or 1440p. All three players resolve targets
from the same logical state and verify the transforms on comparison.

Run the [character study](character-art.md) to inspect close views,
gear and motion in isolation. Captures from each scene include the
character asset and pose shader digests.

The client generates distant snow ridges, stepped waterfalls, cliff gardens,
towers and suspension bridges from local geometry. A waterfall uses an
arched surface with time and transverse coordinates for foam. The second
spillway starts from the landing pool of the first. Water and foam have
no fluid simulation. Wind, water and clouds follow replay time. The sun
also controls sky colour, highlights and the 2048-square shadow map.
The viewer bounds the local light list at 24, with moving lights first,
and adds contact darkening for up to 12 footprints. The lean option
prunes foliage, uses a single shadow lookup and omits the high
cloud and valley mist detail. Both tiers use four coverage samples per
pixel. The full tier also uses [dynamic indirect light](bounce.md). Set `--gi on`
to enable it on lean. F5 cycles daylight, dusk and night. If the field was
allocated at startup, F6 cycles the composite, the bounce alone and the
base lighting. F8 switches between one and two diffuse bounces.
Set `--gi-levels 1`, `2` or `3` to allocate the base grid, add a near
grid or add both near and outer grids. F9 cycles the available counts.
See the [grid exercise](bounce.md#near-and-distant-receivers).
The full tier also traces [reflections](reflections.md) in these grids.
F10 cycles between the regular view, the reflected geometry alone and
the base materials. Use `--reflections off` to skip the extra work.
[Lotus Crossing](lotus-crossing.md) also uses a reflected camera over
the pond. Compare `--water planar` and `--water field` on the same route.
[Optional mesh archives](mesh-streaming.md) page static
detail from disk under a separate vertex buffer budget. The procedural
path keeps its static mesh in memory.

Use F7 to inspect [contact, bloom and light shafts](optics.md). Start
with `--post off` to skip their texture allocations. The `post-lab` command
checks visibility, glow, the HUD and depth in a small test room.

## Frame measurement

The benchmark advances the bundled encounter one turn per frame. It
warms up for 12 turns, then times 12 to 1,800 frames at 1280 by 720. The
reported trace includes warmup. Use the same frame count when comparing
traces. Frame time starts **after** advancing the rules and includes
building the moving geometry, encoding commands, submitting them and
waiting for GPU completion. The nested submission interval starts after
building the geometry and HUD. Neither interval includes file readback,
window presentation, network traffic or the time to simulate a turn.

The environment pass based on `4ce0d8e` used the release build on a
GeForce RTX 4070 Ti with driver 621.47. Three runs of 180 measured
frames per configuration gave these ranges in milliseconds. The baseline
used the preceding scene with the same timing harness.

| Scene | Static triangles | Geometry setup | Frame p50 | Frame p99 | Submit and wait p50 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Earlier scene | 72,976 | 10.4–13.5 | 2.56–3.03 | 7.28–13.70 | 0.92–1.08 |
| Full | 632,249 | 61.9–62.9 | 2.59–2.77 | 3.01–5.15 | 1.44–1.55 |
| Lean | 418,061 | 39.6–43.4 | 2.32–2.60 | 2.68–3.29 | 1.19–1.38 |

All nine runs ended on the same trace. The larger scene takes more time
to generate and submit. The ranges describe a local observation on a shared
machine. They cannot establish a speedup or a hardware requirement.

The Linux reference adapter was llvmpipe with Mesa 25.2.8 and LLVM
20.1.2. For 48 measured frames each, median software frame times were
345.9 ms on full and 245.8 ms on lean. Software rendering is useful for
correctness checks and misses the 60 Hz budget on both tiers.

We captured day at turn 62, dusk on lean at turn 142, night without the
HUD at turn 130 and the day traversal at input 134. All 27 views repeated
exactly on each adapter. All cross-adapter pairs passed the
[image checks](lantern-player.md#capture-acceptance-criteria). The largest
mean error was below 0.189 levels and the largest fraction above 24 levels
was under 0.014%. Recorded turns matched byte for byte. A second capture
of turn 62 with night lighting retained the same history and was rejected
as a comparison against the day image set.
