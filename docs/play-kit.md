# Native 3D play kit

Build a local archive for a player or a coding agent. Choose from six
sample worlds with twelve launchers and an optional editor. [Start here](../viewer/examples/playkit/START-HERE.md)
covers a first edit, a local four-seat party, illustrated reports,
controls, camera plans and a settlement save. Unpack the entire archive to a private local
directory and keep the original scripts and scenes together.

A separate [Fir Creek kit](fir-creek.md#windows-field-kit) bundles the
opt-in Windows forest player with its pinned CC0 library. Use the
dedicated `--fir-creek PACK` mode by itself with the managed builder. Compact,
detailed and studio builds skip this feature and its data.

The standalone [Ridgewater kit](ridgewater-kit.md) takes photographs of
wildlife from a recording. Give an agent an ordered set of animal behaviors,
then inspect or change the camera plan and verify a retake.

The [Beacon Road kit](beacon-road.md) links four-seat expeditions in
one playable campaign. Compare routes at camp, take over from the guide
and leave a checkpoint for a player or a coding agent.

The [Alder Reach kit](alder-direct.md#make-a-kit) packages a four-builder
brief and camera plan. It includes launchers to watch the build, play
the finished village, save progress and verify a new set of shots.

## Cooked expedition

For your first build, [edit and package a mission](game-editing.md)
from a fresh checkout. The steps below also support existing recordings.

Ship one recorded expedition with the native Windows x64 player. On a
machine with the [pinned toolchain](development.md) and [DXC](bellback-stage.md),
fetch the locked dependencies for `viewer/bellback` and `formats/expedition`
once. From the repository root, prepare `$Artifacts` and `$Scratch` with
the [launcher setup](artifact-retention.md#project-commands).

```powershell
& $Artifacts project $Scratch . playkit bellback --expedition mission action/examples/emberford.json --scene viewer/bellback/examples/trail.json
```

Replace `mission` and the document path with `brief Guide.json` for a mission
and cues or `save Record.json` to carry the recorded seats and any world
placement. Use a scene with `expedition` set to true. The builder checks
each turn against the source before packing.

To change only the view or to ship a product built on Linux, replace
`mission action/examples/emberford.json` with `cooked Journey/trail.tvx ID`.
Pass the full trusted file ID from the original cook. The builder copies and
verifies those bytes directly. No mission, cues or save are needed.

The launcher also pins a separate [compiled view](cooked-views.md) in
`scene.tvv`. The shipment retains `scene.json` for direct edits. Changes to
it affect explicit `--scene` commands. Start and Play keep using the pinned
view. To replace it, cook a new view or rebuild from the same trip.

For either path the builder extracts the ZIP, compares
the standalone and player results, inspects both endpoints, exports a
save and rebuilds the same bytes. These archive checks run without a GPU.

The [player guide](../viewer/examples/playkit/EXPEDITION.md) covers
`Start.cmd` for replay and `Play.cmd` for hands-on control. The
[shared data](../formats/expedition/README.md) needs no authoring
directory. It contains recoverable mission details and the actual orders.
Distribute a recording only if those details can be shared. Send the
archive digest through a trusted channel.

## Blade workshop

Build a self-contained [attack lesson](../viewer/examples/playkit/WORKSHOP.md)
on Windows x64 with the pinned toolchain and the DXC setup from the
[dedicated player](bellback-stage.md). Start from the repository
root with PowerShell 7 and the same launcher setup.

```powershell
cargo fetch --locked --manifest-path tools/strikes/Cargo.toml --target x86_64-pc-windows-msvc
cargo fetch --locked --manifest-path viewer/bellback/Cargo.toml --target x86_64-pc-windows-msvc
& $Artifacts project $Scratch . playkit bellback --bellback-workshop
```

This option adds the [offline strike tool](../tools/strikes/README.md),
a low blade path, an editable repair and both recordings. The build
finds the height boundary from the installed guide, bakes the miss
and solves it from the resulting save. After unpacking, the test
checks both hits with the player, reproduces the solution and compares
the two recordings, brief, report and path viewer byte for byte. The
[Cinder Bend exercise](expedition-projects.md#apply-a-weapon-edit)
uses the extracted tools to lower a blade, rebuild the guide, correct
the hit and verify the resulting project. The builder also verifies
that the installation did not change.

The usual `--bellback` kit keeps its original selection of binaries.
The extra authoring tool runs in its own process. No external editor
or graphics device is needed for the repair or inspection commands.
Open the recordings on a supported D3D12 machine.

## Build and verify

Use the [pinned toolchain](development.md) on the target machine. The two
targets are x64 Windows with the MSVC toolchain and x64 Linux with glibc.
Use a trusted checkout, native compiler tools and a writable local Cargo
cache. Use the [managed project commands](artifact-retention.md#project-commands)
from the repository root. The command tests the packager before building
the kit. When adapting a direct Cargo example, omit the final output
directory. Each stage key must be fresh. Leave it unset to generate
one automatically and read the retained product path on stderr.

On Linux, populate the pinned cache before going offline. The example
uses the default store and lane.

```sh
bash tools/check.sh locks
TAKTVALE_STAGE_KEY=compact bash tools/check.sh playkit viewer
TAKTVALE_STAGE_KEY=detailed bash tools/check.sh playkit viewer --mesh
cd "$HOME/taktvale-phase1/taktvale-stage-playkit/product-detailed/dist"
sha256sum -c *.sha256
```

On Windows, prepare `$Artifacts` and `$Scratch` in PowerShell as shown in
the [launcher setup](artifact-retention.md#project-commands).

```powershell
cargo fetch --locked --manifest-path action/Cargo.toml --target x86_64-pc-windows-msvc
cargo fetch --locked --manifest-path viewer/Cargo.toml --target x86_64-pc-windows-msvc
$previousStage = $env:TAKTVALE_STAGE_KEY
try {
    $env:TAKTVALE_STAGE_KEY = 'detailed'
    & $Artifacts project $Scratch . playkit viewer --mesh
} finally {
    $env:TAKTVALE_STAGE_KEY = $previousStage
}
Set-Location -LiteralPath "$Scratch/taktvale-stage-playkit/product-detailed/dist"
$zip = Get-Item -LiteralPath 'taktvale-play-x86_64-pc-windows-msvc.zip'
$expected = (Get-Content -LiteralPath ($zip.FullName + '.sha256')).Substring(0,64)
if ((Get-FileHash -LiteralPath $zip.FullName).Hash -ne $expected) { throw 'Checksum mismatch' }
```

The builder creates a new product directory for every invocation.
Allow room for the build cache, staging, archive and a second extracted
copy. The detailed kit needs about 2 GB of scratch space in addition to
the build. The packager uses the platform tar utility and builds release
binaries with generic x86-64 instructions and default features disabled.
The standard kit skips the editor UI. Its rules, player, camera plans
and [CLI reports](studio.md#edit-and-report-without-a-window) work
independently of that feature. Pass `--studio` immediately after
`playkit viewer` to add the garden editor and its font dependencies.
Use `--studio` alone or before `--mesh`. The builder checks the enabled
feature against the packaged player's schema, launcher and dependencies.
The Windows target requests a static C runtime. The Linux build depends on
the host toolchain and libraries. Image capture needs a Vulkan device.
Interactive windows also need an X11 session on Linux. [Studio](studio.md) also uses locally installed
fonts. Check those on each destination.

The builder copies the five binaries, camera plans, two editor templates,
JSON scenarios, complete recordings of a hunt and an expedition,
an [editable look](looks.md), notices and a manifest. It can also
cook all four [terrain archives](mesh-streaming.md) with [indexed detail pages](indexed-pages.md). The hunt, garden,
room and village use the corresponding archive with a 24 MiB detail
budget when present. The compact kit generates its own static geometry.
[Emberford](emberford-player.md) and [Ridgewater](ridgewater-trail.md)
stream generated regions in both kits. Both use the same
rules and character assets.

For a garden with the [heron sculpture](scenery-import.md#editable-heron),
supply the exported OBJ when building the kit from the repository root.
The packager uses the islander placement plan. The archive contains
the cooked sculpture. Its source path and the OBJ file stay out of the
kit. Use assets you have the right to distribute.

```sh
bash tools/check.sh playkit viewer --studio --mesh --heron /work/heron.obj
```

## Acceptance checks

The builder extracts into `install test/Taktvale` and hashes the entire
tree before and after running the installed tools. The management CLI
moves a matching extraction to the disposable stage after success. The
original `Taktvale` directory, archives, checksums and probe evidence
stay in the retained product. All of these checks work without a GPU or a window.

- Check the supplied look. Increase the number of cinders in the
  hearth, check the single changed field and undo the edit.
- Recompute the entire expedition from the installed mission, check the
  supplied recording, the eight cameras and the hit at boundary 965.
  Open a stored world and advance to 81 ticks before the recorded finish.
  Run the final ticks with four independent clients on trusted loopback.
  Check a 40-turn gap, four confirmations, an idempotent append and
  a byte-identical export.
  This check needs local TCP sockets. It never contacts an external server.
- Match the wildlife state at tick 1,024 between the rules tool and the
  installed scout. Plan five shots of a specific moving animal.
- Run 155 settlement inputs in the CLI, check 75 committed operations
  and compare the state at tick 775 with a save opened by the store tool.
- Regenerate all 3,600 party turns. Compare their trace with the installed
  party replay and inspect the 42-damage hit at turn 86 with and without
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

## Editable looks

The compact kits with editable looks had the following sizes. The five
JSON sources in the installed look matched byte for byte across hosts.

| Build | Archive bytes | Files | External crate versions |
| --- | ---: | ---: | ---: |
| Windows x64 | 7,569,836 | 256 | 101 |
| Linux x64 | 8,337,468 | 280 | 112 |

Each device reproduced all 13 views of the expedition and wildlife
reports in a second run. All 32 cross-device images passed the
[portable checks](lantern-player.md#capture-acceptance-criteria). Both
clients could use the same Windows hearth clip to increase the cinder
rate from 27 to 77. Each changed all 15 frames, then restored the
original pictures on the same device after undo.

## Expedition kit exercise

The default archives in this earlier exercise contained ten launchers
and no editor font crates. Current kits add two shortcuts for
[Cold Signal](emberford.md#direct-a-fight-and-the-return-trip).
The detailed builds in this table use four terrain archives, the heron
sculpture and the optional editor launcher. These are local measurements.

| Build | Compact bytes | Detailed bytes | Compact files | Detailed files |
| --- | ---: | ---: | ---: | ---: |
| Windows x64 | 7,199,707 | 233,483,139 | 251 | 261 |
| Linux x64 | 7,919,233 | 236,563,406 | 275 | 285 |

Following the [first edit](../viewer/examples/playkit/START-HERE.md#make-a-game-change-without-opening-the-editor)
from the installed kit changed the equipment crafting tick from 377 to
361. The hearth still lit at 465, delivery occurred at 3,790 and one
extra timber remained in the pack. All four travelers earned one
reward each. The eight views of the edit repeated exactly on each
device. All 21 [portable image comparisons](lantern-player.md#capture-acceptance-criteria)
passed across the two devices. They covered eight original views, eight
edited views and five wildlife views. Both versions of the stored lab
matched the supplied expedition recording. Each compact build opened the
two new worlds for nine hidden presentations apiece.

## Earlier local exercise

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
