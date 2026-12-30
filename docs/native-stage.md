# Native stage for procedural scenes

The Windows x64 [D3D12 crate](../rhi/d3d12/Cargo.toml) exposes a
small renderer under the `stage` feature. It uses the same adapter,
direct queue, fences, swap chain, timestamp queries, descriptor and
readback helpers as the [forest player](direct-forest.md). It has no
forest pack or editor requirement. Keep the gameplay state and the
world origin in the simulation. Build the local triangles after taking
an integer difference from that origin.

[Timber Crossing](timber-crossing.md#play-and-photograph-a-take)
uses this path for an interactive window, a bounded hidden window
check, single-frame captures and short pass profiles from the same
accepted actions. The [Ridgewater field camera](ridgewater-camera.md)
uses the same stage with a separate valley shader.
See [first-frame probes](stage-startup.md) for the device handoff,
process limits and local startup comparisons. See [stage pipeline
libraries](stage-pipelines.md) for application cache controls, failure
handling and tests on new executable paths.

## Inputs

For imported meshes, see [Draw a textured, animated GLB](animated-assets.md).
`Stage::with_base_colors` installs an image table on a linear stage.
`capture_textured` and `present_textured` take sampled triangle lists
and share depth and shadows with ordinary draws.

1. Open `Stage::window` with an owned or borrowed window handle or
   `Stage::offscreen` with a fixed image size. Supply a `World` with
   immutable triangles, linear background colour and a square shadow
   side of 512, 1024 or 2048. Set `World::lamp_shadow` to 0 for an
   unshadowed lamp or 128, 256 or 512 for a cube face in pixels.
   Create the window at 1–8192 pixels per
   axis. Resizing to zero suspends the surface until a nonzero resize.
   Captures allow 1–4096 pixels on each axis.
2. Supply `Frame` with the visible actors, overlay and `Lighting`.
   Each list is independent and may be empty. Each triangle has three
   consecutive 40-byte vertices. A vertex uses ten little-endian
   floats for position, normal, RGB and material. The default linear
   mode uses 2 for water, 3 for unlit, 4 for foliage and 6 for metal.
   Reserve 20 for sky, 25 for sparks and 27 for the horizontal mountain
   backdrop. Overlay positions are in output pixels
   from the upper left. The last component gives straight opacity.
3. Supply four world-to-clip rows and three orthographic sun rows
   with depth in [0, 1]. Use a unit vector pointing toward the sun,
   metre-scale normal bias, normalized depth bias, two ambient colours
   and one optional lamp. Use a positive radius for an active lamp.
   Zero emission disables it. See
   [the shader](../rhi/d3d12/src/stage/stage.hlsl) for the falloff.
4. Call `present` to display a frame or `capture` to receive tightly
   packed top-to-bottom RGBA8 sRGB. Call `finish` to drain submitted
   work and collect validation warnings. Errors from the validation
   layer fail the check.

The first upload moves at most 128 MiB to a resident default buffer.
Each retired slot can [share a single upload](https://learn.microsoft.com/en-us/windows/win32/direct3d12/uploading-resources)
between an aligned 256-byte [root constant buffer](https://learn.microsoft.com/en-us/windows/win32/direct3d12/using-descriptors-directly-in-the-root-signature),
an additional 256 bytes for valley or settlement contacts when enabled,
actors, particles and the overlay, up to 32 MiB total. One map writes
the used prefix. Each of the three slots owns its buffer until the
corresponding fence completes. A presentation failure ends the session.
The window path waits for slot reuse, resize and shutdown. Offscreen
readback also waits for its own submission.

## Choose a colour

Each ordinary vertex is ten little-endian `f32` values. Positions are
in metres for the scene and output pixels for the overlay.

| Byte offset | Geometry | Overlay |
| --- | --- | --- |
| 0 | x, y, z | x right, y down, 0 |
| 12 | normal x, y, z | unused, the helper writes 0, 0, 1 |
| 24 | RGB tint | linear RGB |
| 36 | material tag | straight opacity from 0 to 1 |

Use `V::srgb(0x4080c0)` to decode a display colour to linear light.
`V::rgb` only normalizes a 24-bit triple. In `taktvale-view`, use
`mesh.block_rgb(centre, size, V::srgb(hex), STONE)` to preserve dark
colours. The `_rgb` variants of `tri`, `quad`, `block`, `box_axes`, `rod`,
`taper`, `stone`, `halo` and `outline` store floating-point tints directly.
For integer tints, `V::srgb(hex).to_rgb8()` gives rounded linear bytes.
`to_rgb8` clamps and rounds each channel without changing colour space.
Keep floats for the overlay. The sRGB render target encodes the final
blended colour.

| Render path | What happens to the supplied tint |
| --- | --- |
| `Shading::Linear` | The base colour is linear. Material 3 skips lighting. |
| `Shading::Painted` | The shader squares tags 6, 8 and 19 or higher before lighting. Other base colours are linear. The finish for 5 uses `1.65 * base * base`. Tag 3 uses `base * (1.75 + rim)`, so even a front-facing surface brightens. |
| `Shading::Valley` and `Shading::Settlement` | The shader also squares the remaining base tints below 19. These paths have their own surface effects. |
| `Frame::overlay` | All modes blend linear RGB with straight opacity after scene shading. |

The painted palettes use an artistic square and display curve. Applying
a full sRGB decode before squaring a tint can make it much darker.
The procedural sky (20) has its own colour. For special finishes, see
[`illuminate`](../rhi/d3d12/src/stage/stage.hlsl).

For ordinary painted surfaces, fog starts 12 metres from the eye.
At distance `d`, the shader mixes in the haze tint with weight
`1 - exp2(-fog_density * max(d - 12, 0)^2)`. Linear shading uses the full
distance and `mist` as the tint. Set `Lighting::fog_density` to zero to
disable this effect in either mode.

## Draw inside a window callback

Use the [client dependencies](external-consumer.md#start-a-game-in-your-own-crate).
`Stage` is the owned or offscreen type. A stage created with a borrowed
window has type `ScopedStage<'_>` and stays inside its owner's lifetime.
The shell's `Event::Shown` supplies such a handle. Finish and drop the
stage before returning to the host. A leaked stage retains resources
without extending the borrowed window's lifetime.

With winit 0.30 and the `rwh_06` feature, an event loop that stores an
`Arc<Window>` can use `Stage::window(Arc::clone(&window), size, world, options)?`.
The resulting `Stage` owns that clone until the swap chain is dropped.
Leaking it also retains the clone.

This event-driven function takes a stationary scene and a camera.
Use the [fixture's lighting values](../tests/consumer/src/desktop.rs)
for a small floor. Space changes the label background. The loop waits
for an event and retries occluded frames. In the [Windows shell](../rhi/windows/src/window.rs)
a timed wait with no event returns `None`. A close request sends
`Event::Stop`. This static example waits indefinitely between changes
unless a retry is pending. For animation, also set a frame deadline and
handle its timeout by advancing the simulation and drawing the next
frame. Keep `None => break` only for an indefinite wait. Rebuild the
projection when the aspect ratio changes.

```rust
use anyhow::Result;
use std::time::{Duration, Instant};
use taktvale_d3d12::{Options, Presentation, stage::{Frame, Lighting, ScopedStage, Stage, World}};
use taktvale_shell::{Event, Key, Shell};
use taktvale_view::{math::V, overlay};
use taktvale_windows::{player::{Language, text}, window};

fn show(config: &window::Config, vertices: &[u8], light: Lighting) -> Result<()> {
    window::run(config, |shell| -> Result<()> {
        let label = text::label(Language::English, "Space", 18)
            .ok_or_else(|| anyhow::anyhow!("missing label"))?;
        let mut stage: Option<ScopedStage<'_>> = None;
        let mut pending = None;
        let mut size = config.size;
        let mut retry: Option<Instant> = None;
        let mut hud = Vec::new();
        let mut bright = false;
        let mut active = config.activate;
        loop {
            let wait = retry.map(|at| at.saturating_duration_since(Instant::now()));
            let event = shell.next(wait);
            let due = retry.is_some_and(|at| Instant::now() >= at);
            match event {
                Some(Event::Shown(handle)) => {
                    if let Some(mut old) = stage.take() { old.finish()?; }
                    pending = Some(handle);
                }
                Some(Event::Resized(new_size)) => {
                    size = new_size;
                    if let Some(s) = &mut stage { s.resize(size)?; }
                }
                Some(Event::Active(value)) => {
                    active = value;
                    if !active && !due { continue; }
                }
                Some(Event::Key { key: Key::Space, down: true, again: false }) if active => {
                    bright = !bright;
                }
                Some(Event::Key { key: Key::Escape, down: true, .. }
                    | Event::Stop | Event::Gone) => break,
                _ if due => {}
                None if retry.is_some() => continue,
                None => break,
                _ => continue,
            }
            retry = None;
            if size.contains(&0) { continue; }
            if let Some(handle) = pending.take() {
                let world = World {
                    vertices, shadow: 512, lamp_shadow: 0, background: [0.02; 3],
                };
                stage = Some(Stage::window(handle, size, world, Options::default())?);
            }
            let Some(s) = &mut stage else { continue };
            hud.clear();
            let tint = V::srgb(if bright { 0x186558 } else { 0x22293a });
            overlay::rect(&mut hud, [12., 12., 112., 36.], tint, 1.)?;
            overlay::mask(&mut hud, [20., 18.], 1., label.spans(), V::srgb(0xffffff), 1.)?;
            let frame = Frame { light, actors: &[], overlay: &hud };
            if s.present(&frame)? == Presentation::Occluded {
                retry = Some(Instant::now() + Duration::from_millis(100));
            }
        }
        if let Some(mut s) = stage { s.finish()?; }
        Ok(())
    })?
}
```

The [overlay functions](../viewer/presentation/src/overlay.rs) append
triangles, quads, rectangles and coverage runs to a reusable byte vector.
Cache a [label](../rhi/windows/src/player/text.rs) until its language, text
or height changes. Its `spans()` iterator yields horizontal runs with
normalized coverage. Each run costs 240 bytes of the shared upload budget.
Use a scale of 1 and integer origins for one mask pixel per output pixel.
A failed append leaves the earlier bytes intact.

## Valley photographs

`Shading::Valley` takes the integer district origin in metres. The two
spare ambient lanes carry its phase modulo 1024. The shader folds the
material coordinates at matching tile edges. Terrain, moss, stone and
ripples follow the world as the local origin changes. Mountain vertices
use the eye's XZ position and stay out of both shadow maps. As in the
painted encounter, this palette squares authored tints before lighting
and applies a display curve. Material 14 weathers stone, 18 lights
lanterns, 40 draws the bank, 41 shades the river and 42 shades petals.

Use `Stage::set_ground_contacts` before a valley draw to replace the
current list. Each record contains local XYZ and radius in metres. An
empty slice clears all contacts. Up to sixteen fade the light on nearby
ground and plants. Only the strongest shade at a point applies. This
is local ambient darkening independent of sun visibility.

The [wildlife viewfinder](ridgewater-viewfinder.md) can replace a valley's
static triangle list and origin with `Stage::replace_valley`. Supply a
nonempty list within 128 MiB. Clear the old contact coordinates and provide
the new ones before drawing. A cached lamp or another shading mode rejects
replacement. The direct queue orders the upload after earlier draws and
retains the previous mesh through the upload fence. The rig, swap chain
and pipelines stay in place.

## Local shadows

Use a [depth view for each slice](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_tex2d_array_dsv)
and one [cube view](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_texcube_srv)
for shading. Six depth-only draws of a triangle list work without
geometry shaders or array indexing from the vertex shader. The six
90° projections share a near plane at 1/48 of the radius and a far
plane at its full radius. Put the light clear of solid geometry.
Unlit triangles can represent flames, lantern glass and markers.
They do not cast a lamp shadow. Keep the material constant across
a triangle. At a grazing angle a thin blade of grass can receive
some light on its back. Point the normal offset toward the lamp on
both sides, as for the sun.

The first lit frame renders the immutable world and saves all six
faces before drawing any actors. As long as the position and radius
match, [copy the saved depth](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12graphicscommandlist-copyresource)
back and draw the current moving geometry. This combines both sets of
blockers before filtering. Camera changes, animation, changes of light
intensity and temporary darkness preserve the cache. Moving the light
or changing its radius replaces it. A single direct queue orders
writes and copies. The map stays at one sample across window resizes.
A stage without world triangles only clears and draws the actors.

| Face width | Working and saved D32 depth, before allocation overhead |
| ---: | ---: |
| 128 | 0.75 MiB |
| 256 | 3 MiB |
| 512 | 12 MiB |

A width of zero omits both maps and the lamp depth pipeline. For a
disabled map or a light with zero emission, the frame binds a null
cube view and skips the pass. For an active shadow, sample a disk on
the receiver plane with twelve fixed directions. Derive comparison
depth from the major axis of each direction, including over face
edges. [Filtered depth comparisons](https://learn.microsoft.com/en-us/windows/win32/direct3dhlsl/dx-graphics-hlsl-to-samplecmp)
smooth the result. A grid trial repeated grass silhouettes in rows.
The spiral pattern spreads the steps without a moving noise pattern.
The filter width increases with distance. This is an approximation
with a fixed angular size. Very thin contacts can still leak light.

The water layer uses short moving highlights that fade when their
estimated pixel span becomes too small. It projects a horizontal
plane through the supplied camera rows. It does not need a previous
frame or a height texture.

## Coverage and GPU intervals

Use `Stage::window_sampled` or `Stage::offscreen_sampled` with
`Sampling::Four` for 4× MSAA. The original constructors and
`Sampling::Single` draw straight into the output. Four samples require
[quality support](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_feature_data_multisample_quality_levels)
for the sRGB colour and D32 depth targets and support for multisample
loads. An unsupported request fails before the first frame.

The world and overlay share a four-sample colour target. The sunlight
map stays at one sample. [Centroid interpolation](https://learn.microsoft.com/en-us/windows/win32/direct3d11/d3d10-graphics-programming-guide-rasterizer-stage-rules)
keeps shading inputs on covered geometry at silhouettes. The final
pass loads four linear values from a [multisampled sRGB view](https://learn.microsoft.com/en-us/windows/win32/direct3dhlsl/sm5-object-texture2dms)
and writes their mean through the output sRGB view. This handles both
RGBA captures and BGRA presentation with one shader. The two typed
formats need to [match for a direct resolve](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12graphicscommandlist-resolvesubresource).
Budget an additional 28 bytes per pixel for the colour surface and
three extra depth samples, about 24.6 MiB at 720p or 221.5 MiB at
3840 × 2160 before allocation overhead.

Read `shadow_ns` for sun depth and `lamp_ns` for the optional local
depth pass including any cache copy. The local interval is zero when
skipped. The lit scene includes both lookups and the return of the
cube to depth-write state. The overlay includes the return of the sun
map to depth-write state, even when there is no UI. Query `timings()`
after capture or on retirement in a window. The final interval
`resolve_ns` includes the colour transitions and average, and is zero
for one sample. `Stage::measure` submits a synchronous offscreen frame
and returns these intervals without reading back colour. It waits for
one fence per frame. Keep these results separate from queued play.
The submission number
includes any initial geometry copy. These timestamps exclude display
and image readback. Check wall time separately.

## Build and check

Set up [the Windows SDK](direct-forest.md) and run from the project
root. These commands use the local Cargo cache after the initial fetch.

```powershell
$Rhi = 'rhi/d3d12/Cargo.toml'
cargo fetch --locked --manifest-path $Rhi
cargo tree --frozen --manifest-path $Rhi --features stage
cargo test --frozen --release --manifest-path $Rhi --features stage -- stage:: --include-ignored --test-threads=1
```

The build compiles the [listed HLSL entry points](../tools/forest-shaders/src/stage.rs) with the selected
[DXC](https://github.com/microsoft/DirectXShaderCompiler) before
launch. `stage::SHADER_MANIFEST` identifies the SDK, flags, build
inputs, source and DXIL. It carries a BLAKE3-256 identity for the
set. The source is self-contained. The feature excludes the WGSL
translator from its build tree when used alone. The forest and
compatibility checks retain their translation path so their shader
inputs remain comparable with wgpu.

The Windows Graphics Tools test renders a 65 × 65 scene on WARP.
It moves an occluder into and out of the light, checks a backlit
leaf with and without that occluder and tests sRGB conversion,
depth and straight-alpha overlay composition, and reads the frame again
after all slots have been reused. It also rejects a partial triangle.
In the backlighting test the initial receiver offset followed the
normal on the dark side, shadowing the leaf itself. A sun-facing
offset on either side gave green codes 149 in open light and 63
behind the blocker. The test checks these against the linear shading
formula and sRGB transfer within one code.

A second WARP test covers a red surface and a green overlay edge.
Two bright samples out of four give an sRGB code near 188. A strip
a quarter of a pixel wide spans a full colour gradient. On WARP it
covers one sample at the midpoint. Centre extrapolation gave 137 in
one direction. The test now expects about 99 in both directions for
the world and overlay and alternates measurement and capture across
slot reuse.

The lamp tests check all faces and two face boundaries on a 41 × 41
target. A blocker away from the centre of the camera must shade the
centre receiver. Emissive geometry in the same place must leave it
unchanged. The four-sample case moves an actor into and out of a lit
region, tests a light move, dark interval and radius change, and
checks identical pixels after reusing the static depth. A grazing leaf
gave red code 122 before correcting the normal offset. The corrected
value was 127, matching the unoccluded lighting equation. Adding a
blocker gave 69. Another test scans a straight shadow edge at a face
width of 512 to catch long constant steps. It covers one orientation.

Temporal reconstruction, material textures, material graphs and
migration of the other samples remain separate work.
