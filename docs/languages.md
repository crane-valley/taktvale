# Language and runtime decisions

Accepted for new work. The [design](design.md) owns gameplay and wire semantics. This decision assigns the implementations and defines when to reconsider them. Phase 1 targets trusted local experiments on Linux. No public service or production client is approved by these decisions.

## Defaults

| Component | Choice | Boundary |
| --- | --- | --- |
| Authoritative rules in the research build | Rattle with AnTT specifications and proofs | Total, bounded integer transitions and canonical records. Keep the proof-bearing executable free of foreign calls. |
| Native host and dedicated server | Rust | Validate inputs, track history, own networking, persistence, region scheduling, rendering submission, audio and resource budgets. Keep presentation data out of accepted inputs. |
| Verification, build orchestration, asset conversion and editor commands | Rust | One headless entry point per operation. Keep the test oracle independent of production code. Use shell only to select an environment, acquire a lock and launch tools, or to bootstrap the pinned compiler. |
| First viewer and GPU code | Rust, wgpu and WGSL | Use a single shader source per stage. Limit GPU work to presentation. Headless servers have no graphics dependency. |
| Rich editor UI | Rust first. C# on .NET is the approved alternative if the UI trial below warrants it. | A separate desktop process calls the same versioned Rust commands. No managed runtime requirement for players, servers or proofs. |
| Native SDKs | C++ only for a required integration without a suitable Rust interface | Keep ABI adapters small, platform-specific and outside the worker. Exclude client SDKs from servers. |
| CPU-specific paths | Scalar Rust, then architecture intrinsics, then narrowly scoped assembly if justified | Keep a portable reference. No handwritten assembly in the simulation or proof path. |
| Digital content creation (DCC) | Python only where a DCC application's integration API requires it | A thin import or export bridge hands data to a bounded Rust tool. No Python requirement for engine builds, tests, CI, replay, servers or the editor command API. |

Today the project needs Rust and Rattle/AnTT, the bootstrap and their build prerequisites. Do not add a scripting VM for data that a bounded schema can express. Reopen scripting when a concrete authoring workflow needs programmable behavior. Specify resource limits, permissions, replay and migration semantics first.

## Authority and performance

**Research.** Keep the verified worker on the Phase 1 path. The pinned [Rattle repository](https://github.com/anthropics/rattle) describes a research preview. Its [threat model](https://github.com/anthropics/rattle/blob/main/rattle/docs/THREAT_MODEL.md) assumes x86-64-v3 and a Linux machine model. Separate processes preserve the checked binary boundary. A pipe alone provides no security sandbox. Keep downloaded content and raw network input outside the worker. The current build is a single-request test vehicle.

**Phase 1 exit.** Measure a persistent worker after batching, including send, validation and history replacement. In each of three warm trials of 10,000 requests, target p99 of at most 2 ms for one tick and 8 ms for a 12-tick correction, as in the [acceptance suite](design.md#acceptance-suite). Record cold start, memory high-water mark, copy volume, scheduler stalls and tail latency separately. Submit a correction in one bounded batch. A timeout pauses or retries a request without changing logical history. Never branch gameplay on elapsed time.

**Before Phase 3.** The server orders commands and owns outcomes. Rust clients can predict movement and reconcile snapshots without running a Rattle binary on each platform. Require a reproducible checked build for every target that claims verified execution. Before any deployment, review toolchain support, hostile input isolation, crash recovery, maintainability and load on the actual server CPU. If those gates or latency fail, retain Rattle as an offline specification and replay checker. A separate constrained Rust implementation may then be evaluated for live rules. Require an explicit version decision, fresh evidence and independent comparisons. Do not ship the test oracle, silently switch implementations on a timeout, or transfer a Rattle proof to Rust.

| Data class | Required agreement |
| --- | --- |
| Logical rules and persisted game facts | Identical version, starting state and accepted log must produce identical canonical state and ordered events. Use checked fixed-width integers, explicit rounding, stable IDs and deterministic reductions. |
| Server-side candidate generation and jobs | Parallel execution is allowed. Canonically order and validate candidates before a commit. Record external decisions needed for replay. If ordering changes an outcome, block the change. |
| Client prediction and presentation | Corrections are expected. Interpolation, animation, GPU results and speculative effects never award hits, items or currency. |

**Before Phases 4–7.** Keep collision decisions and gameplay-relevant animation samples quantized and versioned. Stream bounded regions and deltas. Avoid a full-world copy per tick. Derive limits for entities, candidate pairs, queues, memory, snapshot size and recovery time from the smallest supported host. Test saturation, disconnects, retries, duplicate transfers and save upgrades. Refuse admission or backpressure at a documented boundary. Preserve committed facts through retries. Cross-target replay tests compare bytes before performance results count.

## Runtime exceptions

- **C# and .NET.** Try selection, property editing, undo and redo, and large-scene inspection against the Rust command API. Compare native and managed prototypes only if the first UI lacks required accessibility, docking, inspection or extension facilities. Record edit latency, GC pauses, memory, viewport integration and the effort to add a property and its tests. Choose C# if it measurably improves the workflow within agreed budgets. Keep a single schema and a Rust validator. [.NET GC latency modes](https://learn.microsoft.com/en-us/dotnet/standard/garbage-collection/latency) do not guarantee a frame deadline. [Native AOT](https://learn.microsoft.com/en-us/dotnet/core/deploying/native-aot/) restricts dynamic loading and code generation. Check plugin requirements before selecting it.
- **C++ and assembly.** Prefer process isolation for risky importers. For a required in-process SDK, define a [small C ABI](https://learn.microsoft.com/en-us/cpp/cpp/portability-at-abi-boundaries-modern-cpp) with sized buffers, fixed-width fields, opaque handles, explicit lifetimes and same-side deallocation. Translate failures locally and forbid [unwinding across the boundary](https://doc.rust-lang.org/nomicon/ffi.html). Test malformed inputs and run sanitizers. Profile first. For a measured CPU bottleneck, use [runtime feature detection](https://doc.rust-lang.org/std/arch/), exercise scalar and accelerated paths and compare outputs on supported hardware. Require a repeatable end-to-end gain over compiler output before accepting assembly. Document register and alignment assumptions.
- **Shaders.** Start with [WGSL through wgpu](https://wgpu.rs/doc/wgpu/documentation/shaders/index.html). Before building a 3D material library, test representative skinning, terrain, lighting and compute on target devices. Check compilation, reflection, buffer layout, debug tooling, GPU time and memory. If required features or platforms fail, evaluate [HLSL with DXC](https://github.com/microsoft/DirectXShaderCompiler) for DXIL and SPIR-V and verify every remaining backend separately. Choose a single authoring path before scaling. [WGSL floating-point rules](https://www.w3.org/TR/WGSL/#floating-point-accuracy) allow rounding variation. Visual comparisons need tolerances.

## Development contract

Use [the Rust CLI](development.md#verification-commands) for local checks and automation. Support command-line reproduction, nonzero failures, readable logs and structured evidence. Keep Cargo dependencies locked and generated artifacts outside source directories. For new authoritative code, prohibit unchecked arithmetic, order-dependent hash iteration and hidden inputs such as wall clocks. Default to safe Rust. Any unsafe integration needs a narrow reviewed interface and an ownership test.

When implementations disagree, save the smallest failing frame, map, version, build hashes and first differing tick. Check the written rules and independent expectations, add a regression and repair the faulty side. Never update expected output solely to match a program. A rules change requires a version decision and replay migration tests. Before making any runtime mandatory, measure a clean build, incremental check and a representative change by a developer or agent, including diagnosis and recovery from a deliberate error.
