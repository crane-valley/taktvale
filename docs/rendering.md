# Rendering goals

Make dense, legible 3D scenes playable on the client. Keep presentation
independent of integer rules, collision, server state and replay. A change
in camera, lighting quality or available graphics memory must leave the
same recorded input history playable. A headless host needs no GPU or
content creation tools.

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

This is a development target. The [initial player](lantern-player.md)
and [combat viewer](bellback-player.md) establish the starting point.
