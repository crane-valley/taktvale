# Forest compatibility tool dependencies

The [tool lockfile](Cargo.lock) uses the same registry package versions
and checksums as a subset of the [viewer lockfile](../../viewer/Cargo.lock).
The [project inventory](../../THIRD_PARTY_NOTICES.md#rust-packages) lists
their licenses. The test `probe_registry_entries_match_the_viewer_inventory`
checks this subset when either lockfile changes.

The CPU build uses anyhow, serde, serde_json and sha2. The optional reference
build adds pollster and wgpu. The optional native probe uses the project's
D3D12 crate and its Windows bindings. Naga translates the WGSL at build
time through the project shader bridge. The Windows SDK and DXC stay on
the build or test machine. The [forest credits](../../docs/forest-pack.md#credits-and-terms)
cover the local source assets. The tool reuses the project's archive reader,
writer and viewer backend selection in place.
