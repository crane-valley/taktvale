# Native 3D play kit

Build a local archive for a player or a coding agent. It opens into four
sample worlds using seven small launchers. [Start here](../viewer/examples/playkit/START-HERE.md)
covers controls, a turn-by-turn combat investigation, editable camera
plans and a settlement save. Unpack the entire archive to a private local
directory and keep the original scripts and scenes together.

## Build and verify

Use the [pinned toolchain](development.md) on the target machine. The two
targets are x64 Windows with the MSVC toolchain and x64 Linux with glibc.
Use a trusted checkout, native compiler tools and a writable local Cargo
cache. Populate the cache for both crates before going offline. For
example, on Linux run the following from the repository root.

```sh
cargo fetch --locked --manifest-path action/Cargo.toml --target x86_64-unknown-linux-gnu
cargo fetch --locked --manifest-path viewer/Cargo.toml --target x86_64-unknown-linux-gnu
cd viewer
cargo test --frozen --release --no-default-features --example playkit
cargo run --frozen --release --no-default-features --example playkit -- "$HOME/compact"
cargo run --frozen --release --no-default-features --example playkit -- --mesh "$HOME/detailed"
cd "$HOME/detailed/dist"
sha256sum -c *.sha256
```

On Windows use PowerShell from the repository root.

```powershell
cargo fetch --locked --manifest-path action/Cargo.toml --target x86_64-pc-windows-msvc
cargo fetch --locked --manifest-path viewer/Cargo.toml --target x86_64-pc-windows-msvc
Set-Location viewer
cargo run --frozen --release --no-default-features --example playkit -- --mesh "$HOME/detailed"
Set-Location "$HOME/detailed/dist"
$zip = Get-Item -LiteralPath 'taktvale-play-x86_64-pc-windows-msvc.zip'
$expected = (Get-Content -LiteralPath ($zip.FullName + '.sha256')).Substring(0,64)
if ((Get-FileHash -LiteralPath $zip.FullName).Hash -ne $expected) { throw 'Checksum mismatch' }
```

Use a new directory inside a trusted local parent for every invocation.
Allow room for the build cache, staging, archive and a second extracted
copy. The detailed kit needs about 2 GB of scratch space in addition to
the build. The packager uses the platform tar utility and builds release
binaries with generic x86-64 instructions and default features disabled.
The kit explicitly enables the optional `studio-ui` feature for the viewer
and includes its dependencies in the notice inventory. Standard player
builds can use [CLI reports](studio.md#edit-and-report-without-a-window)
without compiling the GUI.
The Windows target requests a static C runtime. The Linux build depends on
the host toolchain and libraries. The player needs a Vulkan driver, plus
an X11 session on Linux. [Studio](studio.md) also uses locally installed
fonts. Check those on each destination.

The builder copies the five binaries, camera plans, two editor templates, JSON scenarios,
a complete four-seat recording, notices and a manifest. It can also
cook all four [terrain archives](mesh-streaming.md) with [indexed detail pages](indexed-pages.md). Launchers select
the corresponding archive and a 24 MiB **detail** budget when present.
The compact kit generates its own static geometry. Both use the same
rules and character assets.

For a garden with the [heron sculpture](scenery-import.md#editable-heron),
supply the exported OBJ when building the kit from the viewer directory.
The packager uses the islander placement plan. The archive contains
the cooked sculpture. Its source path and the OBJ file stay out of the
kit. Use assets you have the right to distribute.

```sh
cargo run --frozen --release --no-default-features --example playkit -- --mesh --heron /work/heron.obj /work/garden-kit
```

## Acceptance checks

The builder extracts into `install test/Taktvale` and hashes the entire
tree before and after running the installed tools. All of these checks
work without a GPU or a window.

- Run 155 settlement inputs in the CLI, check 75 committed operations
  and compare the state at tick 775 with a save opened by the store tool.
- Regenerate all 3,600 party turns. Compare their trace with the installed
  party replay and inspect the 42-damage hit at turn 62 with and without
  a recording in the player.
- Check the [garden trajectory](lotus-crossing.md) from the installed
  scene against all 397 inputs.
- Inspect both Studio templates, take away the first jump on the bridge
  route and compare the edited trajectory against the installed headless runner.
- Match the four scene camera plans and the fair plan. Check all twelve
  source parts in a fresh character draft. In the detailed kit, verify
  every terrain page before packing and after extraction.

Require exit status zero and `installed_checks: true` in the JSON result.
Keep only the archive and its checksum in `dist` for transfer. Keep the
rest for diagnosis if a check fails. A digest detects a damaged copy.
Authenticate the source independently. These are unsigned development
builds. The builder neither publishes them nor installs background services.

Inspect `kit.json` for the target, compiler, crate list, license choices,
page counts and SHA-256 of each payload file other than the manifest itself.
The package inventory covers the resolved native Cargo graphs and may
include build dependencies. Review [notices](../THIRD_PARTY_NOTICES.md)
and actual runtime requirements again before external distribution.

## Local exercise

With the player from `3064905` and the original terrain format, built
and extracted on each development host, the compact and detailed archives
had these sizes. See [indexed pages](indexed-pages.md) for the newer measurements.

| Native target | Compact bytes | With three archives | Files in detailed kit | External crate versions |
| --- | ---: | ---: | ---: | ---: |
| Windows | 5,987,455 | 192,932,309 | 239 | 101 |
| Linux | 6,632,721 | 194,517,472 | 263 | 112 |

The two extracted party tools produced byte-identical sessions from a
Windows player host and a Linux dedicated host with four scripted seats.
Both matched the included recording. Each local pair of six impact
images repeated exactly. All 18 cross-adapter comparisons passed the
[portable checks](lantern-player.md#capture-acceptance-criteria), including
12 views using the same Windows-cooked archives on both platforms.
On Windows the three detailed scenes each ran for nine presented frames
in a hidden window. These checks used one computer with two development
environments. A clean operating system install, signing, public download
and remote hosting remain separate work.
