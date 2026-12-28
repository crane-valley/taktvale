---
status: accepted
date: 2026-12-28
---

# Split rendering into a device contract, a frame graph, a kit and the game

## Context and problem statement

[Native backends](0001-native-client-backends.md) need an interface that
Direct3D 12, Vulkan and Metal can all implement. Today `rhi/d3d12` holds two
renderers, `stage` and `forest`, that share little and expose Direct3D 12
types. A game that needs its own look has to write a renderer from nothing.
What belongs in the engine, and what belongs in a game?

## Decision drivers

- One contract that the stage, the forest and a game can all use.
- A game's look is written once and runs on every backend.
- Costs of tile GPUs are visible in the interface from the start.
- The engine takes in only what a second user has shown to be general.

## Considered options

1. Layers: `gpu` (contract), one backend for each API, `frame` (graph), `kit`
   (features as a library) and the game's own recipe.
2. A scene renderer in the engine that takes meshes, lights and materials.
3. Separate renderers for each platform behind a scene interface.

## Decision outcome

Option 1.

- `gpu` has traits and plain types and no implementation. The backend is chosen
  when the client is built. `gpu` names no API type.
- A client that names its backend may go below. Each backend gives its device,
  queue, resources and command lists to code of the client, between two passes or
  inside one. The graph orders that work and knows which resources it has. This is
  where upscalers, latency tools and renderers for one API come in.
- `gpu` says what a device can do, in two lists: what the contract has calls for,
  and what only a way below reaches. Shaders declare features, not a shader model,
  because only Direct3D has those.
- `frame` orders passes and derives barriers, store operations and memory that
  passes share. It has no thread of its own.
- `kit` offers features that a recipe calls: shadow maps, culling, instances,
  mips, bloom, temporal jitter, occlusion. It never calls the game back.
- A game owns the frame recipe, its shaders and its content.
- A `null` implementation checks every call against declared limits, without a
  GPU. The limits of phones come from the Vulkan profile
  `VP_ANDROID_vulkan_profile_2022`, called `VP_ANDROID_baseline_2022` until
  2025.
- The graph gives each pass its attachment formats as one value, and a pipeline
  takes that value whole.
- Every backend passes one shared test of the contract that compares bytes and
  pixels.
- Shaders are HLSL. One compiler writes DXIL and SPIR-V from it. The build
  compares every binding and structure with the Rust side and fails on a
  difference.

A part goes to a backend when it calls an OS or GPU API, to the game when it
needs a rule, place or look of that game, and to `kit` or `frame` when the game
and another existing user need the same mechanism. Everything else stays in the
game, written against `gpu` and `frame` only.

### Consequences

- Good, because a new game starts from features and not from an API.
- Good, because checks for phone limits run in every test without a phone.
- Good, because `stage` and `forest` can move onto the contract.
- Bad, because `stage` and `forest` have to move, or the engine keeps two
  interfaces to one API.
- Bad, because indirect commands that change vertex and index buffers have no
  portable form. The forest has to pack its meshes into shared buffers.

### Confirmation

- `gpu`, `null`, `frame`, `kit` and a game's recipe build without an OS or
  graphics crate and for an ARM64 target.
- The shared test runs every promise of the contract on each driver.
- A Vulkan backend draws the same scene as the Direct3D 12 backend and the
  pictures are compared. Done in the trial below.
- Before the contract is called stable, the same scene runs on an Android phone.
  Both backends present in a window already, see below.

## Evidence

One scene of a game was moved from OpenGL 3.3 to this structure, on a
GeForce RTX 4070 Ti at 1920x1080 over 157 recorded frames. Direct3D 12 came
first, then Vulkan 1.1 with the features of the phone profile.

Direct3D 12:

- The debug layer and GPU validation reported nothing.
- The mean difference to the OpenGL picture was 0.86 of 255 with the same
  dither pattern.
- GPU time was equal within the noise, about 4.9 to 5.0 ms.
- CPU time was not lower. Video memory was 966 MB against 1155 to 1218 MB.
- The limits of the phone profile held with a smaller shadow map, another
  format for normals and no anisotropic filtering.

Vulkan:

- Core, synchronization and GPU-assisted validation reported nothing, and
  neither did the first two on the simulated phone profile.
- The shared test passed on the NVIDIA driver, on the simulated profile and on
  lavapipe, a Vulkan driver without a GPU.
- Eight rules of the contract became stricter. None needed a type of an API, and
  the recipe kept its passes.
- The mean difference to the Direct3D 12 picture was 1.23 of 255. Particles are
  placed by a hash that no two compilers round alike.
- Video memory was 1059 MB.
- The NVIDIA driver sometimes crashes when a process closes its last Vulkan
  instance and opens another. A process has to keep one instance until it ends.
- GPU time was 4.5 to 4.8 ms, against 4.8 to 5.1 ms for Direct3D 12 in the same
  series. CPU time could not be told apart on a busy machine.

Both backends present to a window, and the picture on the screen equals the one
drawn without a window.

The Vulkan backend draws the same scene in an app on the Android emulator, at
every turn of the display. The contract did not change for it. The lighting
pass differs from Windows in 0.15 to 0.33 percent of its texels, and the cause
is not known.

Cost of the contract on Direct3D 12, against direct calls with 10000 draws:

- GPU time was the same.
- A draw took 28 ns against 22 on the CPU, one with a change of pipeline, vertex
  and index buffer 94 against 86, a call with one barrier 330 against 230.

A review of what Direct3D 12 offers and the contract does not led to three
additions, built on both backends: compute shaders that write textures, the way
below, and the lists of what a device can do. The shared test covers them, with a
compute pass and a mesh shader that call each API directly. The contract got one
access, one binding and one trait for it, and no type of an API. Thirteen formats
can be written on the portable profile, and no shader feature is promised there.
A compute queue, draw counts from a buffer, reads of single samples and stencil
stay open until a renderer needs them. So do a swap chain made by somebody else
and textures brought in from outside.

Nothing ran on Metal, a phone or a GPU of another vendor. ARM64 code ran only
under the translation of the emulator.

## Open questions

- Which part of the engine owns the long-lived recording threads?
- How does a game lower its resolution without new targets during play?
- Does a read behind the end of a buffer have to be safe on every backend, and
  what does that cost on a phone?
