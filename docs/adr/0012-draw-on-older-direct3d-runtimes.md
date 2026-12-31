---
status: accepted
date: 2027-01-01
---

# Draw on older Direct3D runtimes

## Context and problem statement

The Direct3D 12 backend records every pass with `BeginRenderPass`. Its
[specification](https://github.com/microsoft/DirectX-Specs/blob/master/d3d/RenderPasses.md)
asks a program to check `RenderPassesValid` first. A runtime that does not know
the question must not get these calls. The runtime of Windows Server 2022 is one
of those, and by its age that of Windows 10 is too. The backend never asked. How
does it draw there?

## Considered options

1. Ask for a newer Windows.
2. Ship the [Agility SDK](https://devblogs.microsoft.com/directx/directx12agility/),
   a newer runtime beside the game.
3. Bind and clear targets with the older calls where render passes are not valid.

## Decision outcome

Option 3. The device asks once and then uses one of the two ways for all passes.
The contract of `render/gpu` stays the same, so no game sees a difference.
[MAPPING](../../render/MAPPING.md) says which calls stand for which operation.

Option 1 leaves out players on Windows 10. Option 2 also brings newer features to
older PCs. But every game would have to ship a DLL and export two symbols from its
program, and a driver can still lack what the runtime knows.

`Config::runtime` can force the older ways on a new PC. Barriers and render passes
are separate there, because a Windows from between the two questions has one
without the other. CI plays the shared cases in all forms on Windows Server 2025
and on Windows Server 2022, on the software adapter.

### Consequences

- Good, because a missing answer now leads to defined calls.
- Good, because the older ways run in every test and not only on old PCs.
- Bad, because each change to a pass has to be made twice in the backend.
- Bad, because the software adapter shows no fault of an old GPU driver.
