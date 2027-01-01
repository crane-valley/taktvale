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

Copy [the smallest game](../client/first) into your own Rust 2024 project. It
opens a window on Windows x64, moves a shape with keys, a pad and the mouse, and
goes on when the graphics device is lost. This repository has separate Cargo
manifests and none at the root. With the full checkout in `../engine`, a game
needs two crates.

```toml
[dependencies]
taktvale-client = { path = "../engine/client" }

[build-dependencies]
taktvale-shaders = { path = "../engine/tools/shaders" }
```

Its tests also use `tools/hand` to take the device away on purpose.

[`run`](../client/src/client.rs) opens the window and calls the game. The game
keeps its own loop:

```rust
run(&config, |client| {
    let window = client.window();
    let mut screen = Screen::open(|| open(window))?;
    loop {
        let frame = client.frame(screen.wait(), limit);
        if frame.input.stop {
            return Ok(());
        }
        game.step(&frame);
        screen.draw(&frame.input, |o| game.draw(o))?;
    }
})
```

| Part | What it does |
| --- | --- |
| `Client::frame` | Waits until the display takes a frame and the frame limit is due. Then it returns everything the player did: keys and buttons that are down and that went down, pointer, wheel, pad, window size, focus and the time since the last frame. |
| `Frame::pad` | Buttons and sticks with a dead zone. `raw` has the sticks and triggers as the pad says them. |
| [`Screen`](../client/src/screen.rs) | Calls your closure to open the device, the surface and everything that you make on it. It does so again after a loss of the device. Keep nothing of the device outside of it. |
| [`build`](../tools/shaders/src/build.rs) | Compiles your HLSL in a build script, compares each binding and structure with the Rust side and writes the code to include. It uses the compiler of the newest installed Windows SDK unless `TAKTVALE_SHADERS_DXC` names another one. Keep the shaders in a folder of their own, because a change in it runs the script again. |

Save inside of the closure. When the player signs out or shuts Windows down,
the game gets a stop and the window waits up to four seconds for the closure to
return. Windows may end the process right after that, before `run` returns.

`windows::window::Size::Scaled` opens a window as large to the eye on every
monitor, `Size::Pixels` at so many pixels. One that does not fit on its monitor
opens smaller.
The window shows the icon with the resource number 1 of your program. Without
one it has the default icon of Windows.

The crates below are there as `taktvale_client::{shell, windows, gpu, frame, kit, d3d12}`.
Feature `vulkan` adds the [Vulkan backend](adr/0002-rendering-layers.md). Keep the
rules of the game and their tests in a crate without these dependencies.

| Need | Start here |
| --- | --- |
| Edit earlier inputs | [`taktvale-history`](../host/history/src/lib.rs) gives the state before an edit and the affected input suffix. Commit one (state, events) pair for each input in that suffix. Editing keeps the current cursor. Confirmed inputs are final. Keep a separate undo list if undo removes a turn. |
| Compare two runs | Add [`taktvale-replay`](../action/replay/Cargo.toml) and [implement the adapter](#replay-your-own-inputs). Include everything that affects the recorded result in the replay. |
| Generate shapes, a camera and a HUD | [`taktvale-view`](../viewer/presentation/src/lib.rs) provides `mesh`, `math` and `overlay`. Colours are linear. A mesh has 40 bytes per vertex: position, normal, colour and a material number. The overlay has 24: pixel position, colour and opacity. [Layout and shaders](../tests/consumer/src/layout.rs) of this check read both. |
| Write text | [`text`](../rhi/windows/src/player/text.rs) in `taktvale_client::windows::player` rasterizes a line with the fonts of Windows. |
| Play sound | [`Clips`](../rhi/windows/src/sound/clips.rs) in `taktvale_client::windows::sound` plays short samples. [`Stream`](../rhi/windows/src/sound/stream.rs) calls the game for every frame of sound and tells which one is heard now, for music and for captions that follow it. |
| Draw a frame | [`Plan`](../render/frame/src/lib.rs) orders the passes of a frame, [`kit`](../render/kit/src/lib.rs) has shadow maps, mips, bloom and more. See the [rendering layers](adr/0002-rendering-layers.md). |
| Test a picture without a window | `create_offscreen` and `shown` of the Direct3D 12 device with `Adapter::Warp`, as in the [test of the smallest game](../client/first/src/tests.rs). |

An existing event loop can stay. `create_surface` of a device takes any window
handle, and `Screen` does not need `run`.

[Alder Reach](alder-player.md) is a whole game on these crates.
[Pin a published revision](#dependency-boundary) when moving the client to its
own repository.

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

Use a clean, full Git checkout and the [pinned Rust toolchain](development.md). Commit the candidate locally first. The [runner](../tools/check/src/bin/consumer.rs) reads the manifest, lock, build script, shaders and Rust source files from that commit. The first run needs Git, the Cargo registry or a populated cache, and a temporary directory outside the checkout. Allow Cargo to fetch the local Git source even with a populated registry.

On Linux use the [managed build directory](artifact-retention.md).

```sh
bash tools/check.sh consumer portable
```

On Windows x64, use a local drive for the checkout. Install a Windows SDK for its shader compiler. Choose an absolute build root outside the checkout. Run from the repository root with a desktop session and an audio endpoint for the last command. The desktop check submits a quiet 20 ms pulse.

```powershell
$root = 'D:\build\consumer-checks'
cargo build --locked --manifest-path tools/check/Cargo.toml --bin artifacts --target-dir "$root\launcher"
$tool = "$root\launcher\debug\artifacts.exe"
& $tool project $root $PWD.Path consumer warp
& $tool project $root $PWD.Path consumer desktop
```

| Mode | Required result |
| --- | --- |
| `portable` | Decode Xbox and DualSense reports, apply the focus policy, render a score as an English ordinal and generate a mesh. Save at tick 2, resume in a fresh process and match uninterrupted execution at tick 4. Publish only the new event. Reject a truncated save without modifying it. Check the poses of two textured GLBs and reject twelve malformed variants. |
| `warp` | Also render three 640 × 360 D3D12 frames with the [WARP software adapter](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/directx-warp). Check an opaque swatch, a half-coverage run and the black overlay panel behind them. Moving the block must change some pixels. Restoring it must reproduce every byte on the same run. For the two models, check three more frames against an independent reference and an exact repeat after seeking. |
| `desktop` | Also open a window with [taktvale-client](../client/src/client.rs), draw a text label, submit the block and textured model frames through the swap chain and require that the clock of the audio endpoint runs and passes the end of the pulse. A stream without an output cannot satisfy the check. |

Read the process exit status first. On success stdout contains one JSON object with `format` equal to `taktvale.consumer.v1`, the exact `revision`, `mode`, `checkpoint_tick`, `resumed_tick`, `first_replay_change` (2), `truncated_rejected`, `animated_models`, `malformed_models_rejected`, `model_frames`, `changed_pixels`, `presented` and `heard_frames`. `model_frames` gives `changed` counts per model and `outside_tolerance` counts per time and model. Unrequested device checks have null values. Build diagnostics go to stderr. The runner removes the temporary project and save. The managed target and standard Cargo caches remain reusable.

## Dependency boundary

The source manifest uses paths so [lock validation](development.md#check-cargo-dependencies) and dependency reports can resolve it offline. A path build alone could pass by referring to a neighboring source file. For the acceptance run the runner initializes a separate repository and replaces each direct engine path with a [Git dependency pinned by revision](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#specifying-dependencies-from-git-repositories). The source is the local checkout, including a proposed merge that may have no public branch. This avoids a second remote clone or a dependency on a moving branch.

The staged lock adds that same source to internal packages, including the Windows shader build tool. It retains registry versions and checksums. Cargo metadata must resolve with `--locked` and identify every engine package at that revision. New or missing engine dependencies fail the check. Execution then uses `--frozen`. Inspect a regression with `cargo tree --locked --manifest-path tests/consumer/Cargo.toml` and compare the selected target and feature flags. Use `workflow:consumer` in the [build report](build-evidence.md) to inspect affected inputs.

To adapt the client in another repository, copy only the manifest, the build script and the client’s `src` and `shaders` directories. Replace the eight engine `path` entries with `git = "https://github.com/crane-valley/taktvale.git", rev = "<full published commit>"`, keeping each feature list and target guard. Generate and review the new project's own lockfile. Import crates through their public modules. Keep simulation rules and durable storage in the client. Here `History` provides proposals, confirmation and the resume boundary. The six-byte checkpoint illustrates a client format with a version byte, little-endian tick and score.

## Scope

[CI](../.github/workflows/ci.yml) runs the portable and WARP checks on selected pull requests, the weekly schedule and manual runs. Use `desktop` locally after changing presentation or audio. These checks do not establish physical controller compatibility, visible scanout, audible playback, performance, long-term save compatibility or standalone registry packaging. Some engine crates still use other files in the same Git tree.
