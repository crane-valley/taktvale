---
status: accepted
date: 2026-12-27
---

# Build a native backend for each client platform

## Context and problem statement

[Windows x64](../engine-targets.md) is the only client target. Android and
iOS may follow. The reference viewer uses wgpu and winit, which both support
phones. The Windows client uses its own
[Direct3D 12 RHI](../windows-renderer.md). Which path should a phone client
take, and who controls graphics, audio and input on each platform?

## Decision drivers

- Control every layer that affects frame time, latency, memory and power.
- Use platform and hardware features directly, including those that exist on
  one platform only.
- Keep game rules and content identical on every target.
- Limit how much is rewritten for each platform.

## Considered options

1. Native backends written in the engine: Direct3D 12 on Windows, Vulkan on
   Android and Metal on iOS, with native audio and input on each.
2. Ship the wgpu and winit path on phones.
3. One Vulkan backend for both phones, translated to Metal by MoltenVK.

## Decision outcome

Option 1. The engine defines the abstraction and owns every implementation
behind it. Games call the engine interface and never a platform API.

- Keep the interface thin. For graphics it is a device contract below the
  passes: resources, bindings, pipelines, barriers and passes. Passes are
  written once and run on every backend. A backend records them, places memory
  and chooses queues. The proposed
  [rendering layers](0002-rendering-layers.md) say what lies above it. Sound
  and input get their own interfaces when a phone client is approved.
- Expose platform features as optional capabilities with a defined fallback.
  Do not reduce the interface to what all platforms share.
- Bind directly to platform APIs: Vulkan and AAudio on Android, Metal and
  Core Audio on iOS, and the touch, lifecycle and storage APIs of each OS.
- Keep wgpu as the [reference path](../languages.md#defaults) for comparison.
  It does not ship in a product client.
- Add one platform at a time. Settle the interface with Direct3D 12 and
  Vulkan before starting Metal.

This record adds no phone target to the current product plan. Windows x64
remains the only client target until a separate decision adds another.

### Consequences

- Good, because the engine can fix, measure and tune each platform without
  waiting for a third-party abstraction.
- Good, because portable rules stay independent of the client.
- Bad, because three graphics backends and three audio backends need separate
  maintenance, device tests and driver workarounds.
- Bad, because the first phone release needs more work than option 2.

### Confirmation

- Game and rule crates have no dependency on a graphics, audio, window or OS
  crate. Check the resolved dependency tree of each product.
- Before accepting the Vulkan backend, run one recorded input on Windows and
  on an Android device and compare canonical results per tick.
- Benchmark a backend against the wgpu path on the same device and scene
  before claiming an advantage.

## Evidence

- At `b32ea0d`, `cargo check --lib` passed for `action`, `physics/compound`
  and `viewer/presentation` with the `aarch64-unknown-linux-gnu` target. This
  is a type check. Nothing ran on ARM64, Android or iOS.
- Android names Vulkan its
  [primary low-level graphics API](https://developer.android.com/games/develop/vulkan/overview)
  and states that all 64-bit devices from Android 10 support Vulkan 1.1.
- [Metal shader converter](https://developer.apple.com/metal/shader-converter/)
  accepts DXIL and produces Metal libraries for iOS 17 or later on devices
  with Argument Buffers Tier 2. The Direct3D 12 backend already embeds DXIL.

## Open questions

- Can one HLSL source serve all three backends? A game scene compiled from one
  source to DXIL and SPIR-V and gave the same picture on both. DXIL to Metal is
  untested.
- The Windows players open their window through winit. Decide whether to
  replace it with the platform crate under the same rule.
- Choose minimum OS versions and a device test matrix when a phone target is
  approved.
