# Check a project outside the engine

Start with the [client](../tests/consumer/src/main.rs), its [Windows adapter](../tests/consumer/src/desktop.rs) and the [manifest](../tests/consumer/Cargo.toml). They form one small compatibility test. Its inputs are two synthetic button presses, blocks, an ordinal message, [two animated models](animated-assets.md) and a short PCM pulse. It needs no installed game, existing save, account or running game service.

The client packs its own two synthetic GLBs and a small scene record as
[TVPACK01](../formats/pack/README.md) and [TVPACK02](pack-compression.md).
It checks the paged file is smaller, generates temporary keys, signs
and encrypts the standalone pack, then seals a group and authorizes it
for a [new catalog revision](release-updates.md). It drops the signing
seed before reading the group. It also signs the same cooked data
under a separate [expansion catalog](optional-content.md) with its
own keys, checks a single byte of the scene record, verifies the full
group and rejects a mismatched language pack ID. A background
[protected reader](release-protection.md) resolves both models from the
scene ID. Every product and byte must match a plain reference load before
animation and rendering checks. A shipping client can enable
`protection` and `compression` and keep the writer in a separate build tool.

## Start a game in your own crate

Start in your own Rust 2024 project. This repository has separate Cargo
manifests. There is no workspace manifest at the root. With the full
checkout in `../engine`, these dependencies support a local simulation and
a Windows x64 [window with text](native-stage.md#draw-inside-a-window-callback).

```toml
[dependencies]
anyhow = "1"
taktvale-history = { path = "../engine/host/history" }
taktvale-view = { path = "../engine/viewer/presentation" }

[target.'cfg(all(windows, target_arch = "x86_64"))'.dependencies]
taktvale-d3d12 = { path = "../engine/rhi/d3d12", features = ["stage"] }
taktvale-shell = { path = "../engine/shell" }
taktvale-windows = { path = "../engine/rhi/windows", features = ["window", "player"] }
```

Set [`TAKTVALE_DXC`](native-stage.md#build-and-check) to the absolute
path to the installed x64 Windows SDK compiler **before the first build**
with `stage`, including a check or an offline build. Compile the desktop
module under `#[cfg(all(windows, target_arch = "x86_64"))]`. Keep the rules
and their tests independent of the desktop module.

| Need | Start here |
| --- | --- |
| Edit earlier inputs | [`taktvale-history`](../host/history/src/lib.rs) gives the state before an edit and the affected input suffix. Commit one (state, events) pair for each input in that suffix. Editing keeps the current cursor. Confirmed inputs are final. Keep a separate undo list if undo removes a turn. |
| Compare two runs | Add [`taktvale-replay`](../action/replay/Cargo.toml) and [implement the adapter](#replay-your-own-inputs). Include everything that affects the recorded result in the replay. |
| Generate shapes, a camera and a HUD | [`taktvale-view`](../viewer/presentation/src/lib.rs) provides `mesh`, `math` and `overlay`. See [colour and vertex formats](native-stage.md#choose-a-colour). |
| Open a native window and receive keys | Use [`taktvale-shell`](../shell/src/lib.rs) with [`taktvale-windows`](../rhi/windows/src/window.rs) feature `window`. Feature `player` adds controller decoding and Windows text. Enable `sound` for [PCM playback](../rhi/windows/src/sound.rs). |
| Draw or capture a frame | [`taktvale-d3d12`](../rhi/d3d12/src/stage.rs) feature `stage` accepts an owned or borrowed handle. Use `Stage::offscreen` with the same frame to test without a window. The default adapter is hardware. Select `Adapter::Warp` for a software check. |

For an existing event loop, keep the host and pass its window to the
stage. The [desktop fixture](../tests/consumer/src/desktop.rs) borrows
a winit window, rasterizes a line of text, and shows concrete camera,
shadow, bias and fog values for a nine-metre floor. It also checks the
overlay colours on readback. [Pin a published revision](#dependency-boundary)
when moving the client to its own repository.

## Replay your own inputs

The built-in `taktvale project` and `mcp --projects` commands select
Emberford or Alder Reach. A different project can reuse the read-only
check and inspection loop without linking either game. See the
[consumer adapter](../tests/consumer/src/replay.rs) and
[public entry points](../action/replay/src/lib.rs).

1. Pin `taktvale-replay` to the same Git revision as the other engine
   crates. Implement `Replay` in the consumer. Choose a game ID, success
   label, position unit, sample and maximum number of inputs.
2. Validate the complete source in `open`. Only accept bounded data.
   Apply one input in `advance`. Return its ordered events and expose
   the current state, public view, history digest and outcome. Keep
   simulation and serialization deterministic.
3. Return `taktvale_replay::run_cli::<Adapter>()` from a dedicated
   executable, or call `evaluate::<Adapter>` with command arguments and
   a reader. Use the [same request and result envelope](project-operations.md#input-and-result-contract)
   with your own game ID and source field. The fixture changes the second
   button input, checks the score and event, verifies both endpoints and
   rejects an incorrect expectation, a short prefix and invalid input.

In `open`, return `Fault::at("invalid_input", &format!("inputs/{index}"))`
for a bad array element. The runner prefixes the side and source for
you, for example `observed/recording/inputs/2`. Use `Fault::new` for
errors without a field. In `advance` return a static error code.

The adapter is trusted code linked at build time. An inline request
cannot load it. The library provides no project store, write approval,
MCP server, camera resolver or package recipe. Register those separately
in a trusted host. The two built-in games keep their own recovery readers
and writers. A standalone CLI can use the shared comparison without
access to either store.

## Run the check

Use a clean, full Git checkout and the [pinned Rust toolchain](development.md). Commit the candidate locally first. The [runner](../tools/check/src/bin/consumer.rs) reads the manifest, lock and eight Rust source files from that commit. The first run needs Git, the Cargo registry or a populated cache, and a temporary directory outside the checkout. Allow Cargo to fetch the local Git source even with a populated registry.

On Linux use the [managed build directory](artifact-retention.md).

```sh
bash tools/check.sh consumer portable
```

On Windows x64, use a local drive for the checkout. Set `TAKTVALE_DXC` to the installed [Windows SDK compiler](native-stage.md#build-and-check). Choose an absolute build root outside the checkout and adapt the SDK version to the installation. Run from the repository root with a desktop session and an audio endpoint for the last command. The desktop check submits a quiet 20 ms pulse.

```powershell
$root = 'D:\build\consumer-checks'
$env:TAKTVALE_DXC = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin\10.0.26100.0\x64\dxc.exe'
cargo build --locked --manifest-path tools/check/Cargo.toml --bin artifacts --target-dir "$root\launcher"
$tool = "$root\launcher\debug\artifacts.exe"
& $tool project $root $PWD.Path consumer warp
& $tool project $root $PWD.Path consumer desktop
```

| Mode | Required result |
| --- | --- |
| `portable` | Decode Xbox and DualSense reports, apply the focus policy, render a score as an English ordinal and generate a mesh. Save at tick 2, resume in a fresh process and match uninterrupted execution at tick 4. Publish only the new event. Reject a truncated save without modifying it. Check the poses of two textured GLBs and reject twelve malformed variants. |
| `warp` | Also render three 640 × 360 D3D12 frames with the [WARP software adapter](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/directx-warp). Check an opaque swatch, a half-coverage run and the black overlay panel behind them. Moving the block must change some pixels. Restoring it must reproduce every byte on the same run. For the two models, check three more frames against an independent reference and an exact repeat after seeking. |
| `desktop` | Also borrow a hidden native window, draw a text label, submit the block and textured model frames through the swap chain and require one successful XAudio2 buffer submission. A dropped request cannot satisfy the check. |

Read the process exit status first. On success stdout contains one JSON object with `format` equal to `taktvale.consumer.v1`, the exact `revision`, `mode`, `checkpoint_tick`, `resumed_tick`, `first_replay_change` (2), `truncated_rejected`, `animated_models`, `malformed_models_rejected`, `model_frames`, `changed_pixels`, `presented` and `submitted_buffers`. `model_frames` gives `changed` counts per model and `outside_tolerance` counts per time and model. Unrequested device checks have null values. Build diagnostics go to stderr. The runner removes the temporary project and save. The managed target and standard Cargo caches remain reusable.

## Dependency boundary

The source manifest uses paths so [lock validation](development.md#check-cargo-dependencies) and dependency reports can resolve it offline. A path build alone could pass by referring to a neighboring source file. For the acceptance run the runner initializes a separate repository and replaces each direct engine path with a [Git dependency pinned by revision](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#specifying-dependencies-from-git-repositories). The source is the local checkout, including a proposed merge that may have no public branch. This avoids a second remote clone or a dependency on a moving branch.

The staged lock adds that same source to internal packages, including the Windows shader build tool. It retains registry versions and checksums. Cargo metadata must resolve with `--locked` and identify every engine package at that revision. New or missing engine dependencies fail the check. Execution then uses `--frozen`. Inspect a regression with `cargo tree --locked --manifest-path tests/consumer/Cargo.toml` and compare the selected target and feature flags. Use `workflow:consumer` in the [build report](build-evidence.md) to inspect affected inputs.

To adapt the client in another repository, copy only the manifest and the client’s `src` directory. Replace the seven engine `path` entries with `git = "https://github.com/crane-valley/taktvale.git", rev = "<full published commit>"`, keeping each feature list and target guard. Generate and review the new project's own lockfile. Import crates through their public modules. Keep simulation rules and durable storage in the client. Here `History` provides proposals, confirmation and the resume boundary. The six-byte checkpoint illustrates a client format with a version byte, little-endian tick and score.

## Scope

[CI](../.github/workflows/ci.yml) runs the portable and WARP checks on selected pull requests, the weekly schedule and manual runs. Use `desktop` locally after changing presentation or audio. These checks do not establish physical controller compatibility, visible scanout, audible playback, performance, long-term save compatibility or standalone registry packaging. Some engine crates still use other files in the same Git tree.
