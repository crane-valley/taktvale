# Edit a game on Windows

For a shell-only example, see [Check a change on Linux](#check-a-change-on-linux).

Change one strike in [Emberford](emberford.md), find the first different
event, then build a playable ZIP and verify its replay. Work on a copy.
You can stop after the replay if you only need to test a rule.
For a repeatable check, [pass your edits to the workflow](project-workflow.md#verify-your-own-edits)
to replay, interrupt a save, verify the ZIP and undo in one command.
The workflow checks a guarded list of replacements or a complete
before-and-after source pair for a supported game. Pass the edit request
to `--edits`, keeping the mission file itself for the player and packager.

| Game | CLI command | Project ID | Editable input |
| --- | --- | --- | --- |
| [Emberford](emberford.md) | `frontier` | `emberford` | [Mission](../action/examples/emberford.json) |
| [Alder Reach](settlement-authoring.md) | `camp` | `alder-reach` | [Brief](../action/examples/hearthstead.json) |

## Start in a new directory

Use Windows 10 or 11 x64, [PowerShell 7.4 or later](https://learn.microsoft.com/powershell/scripting/install/installing-powershell-on-windows),
Git for Windows and [Rustup](https://rust-lang.org/tools/install/). Install the
[Visual Studio C++ build tools](https://learn.microsoft.com/cpp/build/vscpp-step-0-installation)
with the x64 MSVC toolset and Windows SDK. For the ZIP, include the x64
shader compiler (DXC). The build and installation checks run without
a GPU, WSL, Rattle or an editor.

Allow network access for Git, Rustup and Cargo. Start in a short
directory only you can write to, for example a new `games` directory
under your user profile. With a trusted checkout, skip the clone and
open its root.

```powershell
if ($PSVersionTable.PSVersion -lt [version]'7.4') { throw 'Use PowerShell 7.4 or newer' }
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
git clone --depth 1 https://github.com/crane-valley/taktvale.git
Set-Location -LiteralPath taktvale
```

## Start each shell

Run this setup from the repository root. If your agent starts a fresh
PowerShell process for each step, start it in the root and **prepend this
block** to each command block below. The setup only sets variables and
defines helpers. The helpers read the current file on each run and show
the CLI's JSON error if a check fails.

Keep the full path to `first-mission` short (aim for 40 characters or
less). Long build paths can cause MSVC linker error `LNK1104` even for an
existing file. You can set `$Scratch` to a different short, absolute path
in the setup. Use the same path in every shell.

```powershell
if ($PSVersionTable.PSVersion -lt [version]'7.4') { throw 'Use PowerShell 7.4 or newer' }
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$env:RUSTUP_TOOLCHAIN = 'nightly-2026-08-15-x86_64-pc-windows-msvc'
$Scratch = Join-Path (Split-Path -Parent $PWD.Path) 'first-mission'
$Tools = Join-Path $Scratch 'tools'
$Cli = Join-Path $Tools 'debug/taktvale.exe'
$File = Join-Path $Scratch 'mission.json'

function Invoke-TaktvaleProject($Request, [int]$ExpectedExit = 0, [int]$Boundary) {
    $PSNativeCommandUseErrorActionPreference = $false
    $Op = @('check')
    if ($PSBoundParameters.ContainsKey('Boundary')) { $Op = @('inspect', $Boundary) }
    $Text = $Request | ConvertTo-Json -Depth 64 -Compress | & $Cli --read-only project @Op
    if ($LASTEXITCODE -ne $ExpectedExit) { throw "project $Op exited $LASTEXITCODE. $Text" }
    $Text | ConvertFrom-Json
}

function Read-TaktvaleMission {
    $Data = Get-Content -Raw -LiteralPath $File | ConvertFrom-Json
    @{ version = 1; game = 'emberford'; observed = @{ mission = $Data } }
}
```

## Build once

Record the revision. Create a new directory outside the checkout and
install the Rust version in [toolchain.lock](../toolchain.lock). If setup
stops after creating your directory, rerun just the last two commands.

```powershell
git rev-parse HEAD
New-Item -ItemType Directory -Path $Scratch | Out-Null
rustup toolchain install $env:RUSTUP_TOOLCHAIN --profile minimal --no-self-update
cargo build --locked --manifest-path action/Cargo.toml --bin taktvale --target-dir $Tools
```

## Find a game and replay the original

```powershell
$Help = & $Cli --help | ConvertFrom-Json
$Help.games.frontier | ConvertTo-Json -Compress
$Base = (Invoke-TaktvaleProject $Help.project.example).observed
$Base | Select-Object outcome, position, trace | ConvertTo-Json -Compress
```

Expect `won` after 3518 inputs. Help returns one JSON object and exits
with code 0. Look up the game by CLI command, for example
`$Help.games.camp`. The two entries with a `project` ID also give the
the `source` key and editable `file`. Use this repository-relative path
or get the
same editable input from the executable. The `get` field gives the
command. Check `sample_matches_file` before using a sample as a baseline.
For the full request schema run `& $Cli --read-only project schema`.

## Edit a copy once

Reduce the guardian's crash damage from 35 to 34. This leaves the
[original mission](../action/examples/emberford.json) and saves intact.

```powershell
& {
    $Source = (& $Cli --help | ConvertFrom-Json).games.frontier.file
    $Mission = Get-Content -Raw -LiteralPath $Source | ConvertFrom-Json
    $Crash = $Mission.boss.moves[1]
    if ($Crash.kind -cne 'crash' -or $Crash.damage -ne 35) { throw 'Check the starting mission' }
    $Crash.damage = 34
    $Mission | ConvertTo-Json -Depth 64 | Out-File -LiteralPath $File -Encoding utf8NoBOM -NoClobber
}
```

## Replay a file

For another Emberford mission, skip the copy step and set `$File` to
its absolute path after the setup in each shell. Replay after each edit.

```powershell
$Run = (Invoke-TaktvaleProject (Read-TaktvaleMission)).observed
$Run | Select-Object outcome, position, trace | ConvertTo-Json -Compress
```

## Verify the example change

Both runs win after 3518 inputs. Pin both endings and the exact first
change before checking the copy. Without `expect`, a difference returns
exit 3, which also covers a lost game. Review both outcomes before
accepting any new change.

```powershell
$Request = Read-TaktvaleMission
$Request.expected = @{ sample = $true }
$End = @{ outcome = 'won'; boundary = 3518 }
$Request.expect = @{
    expected = $End
    observed = $End
    first_difference = @{
        kind = 'events'
        boundary = 1232
        input_index = 1231
        path = '/combat/strikes/0/damage'
        expected = 35
        observed = 34
    }
}
$Pair = Invoke-TaktvaleProject $Request
if (!$Pair.comparison.expectation_matched) { throw 'Unexpected result' }
foreach ($Result in $Pair.expected, $Pair.observed) {
    if ($Result.outcome -cne 'won' -or $Result.position.boundary -ne 3518) { throw 'Unexpected ending' }
}
$First = $Pair.comparison.first_difference
$First | ConvertTo-Json -Compress
if ($First.input_index -ne 1231 -or $First.boundary -ne 1232 -or
    $First.path -cne '/combat/strikes/0/damage' -or $First.expected -ne 35 -or
    $First.observed -ne 34 -or $Pair.expected.trace -ceq $Pair.observed.trace) {
    throw 'Unexpected change'
}
```

Input 1231 changes the strike at boundary 1232. A boundary counts applied
inputs. Remove the check-only expectation with `$Request.Remove('expect')`
before inspecting the two states. Run
`$Seen = Invoke-TaktvaleProject $Request -Boundary 1232 -ExpectedExit 3`
and compare `$Seen.expected.view` with `$Seen.observed.view`.
The native command `frontier inspect 1231` selects the input by its
zero-based index. See [project operations](project-operations.md).

## Build and check the ZIP

Emberford uses the Bellback player. Adjust `10.0.26100.0` to your Windows
SDK version. The [managed packager](artifact-retention.md#project-commands)
builds offline, so fetch the locked dependencies for both the player and
the expedition cooker first.

This block replays the file again, cooks it with the
[scene](../viewer/bellback/examples/trail.json) and uses a fresh stage
key. The packager extracts the ZIP, checks every file and runs the
installed tools. Match the archive digest and packaged replay to this edit.

```powershell
$Run = (Invoke-TaktvaleProject (Read-TaktvaleMission)).observed
$Sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin/10.0.26100.0/x64'
$env:TAKTVALE_DXC = Join-Path $Sdk 'dxc.exe'
foreach ($Name in 'dxc.exe', 'dxcompiler.dll', 'dxil.dll') {
    Get-Item -LiteralPath (Join-Path $Sdk $Name) | Select-Object -ExpandProperty Name
}
Get-Item -LiteralPath "$env:SystemRoot/System32/tar.exe" | Select-Object -ExpandProperty Name
cargo build --locked --manifest-path tools/check/Cargo.toml --bin artifacts --target-dir $Tools
$Artifacts = Join-Path $Tools 'debug/artifacts.exe'
foreach ($Crate in 'viewer/bellback', 'formats/expedition') {
    cargo fetch --locked --manifest-path "$Crate/Cargo.toml" --target x86_64-pc-windows-msvc
}

$env:TAKTVALE_BUILD_LANE = 'edit'
$env:TAKTVALE_STAGE_KEY = [guid]::NewGuid().ToString('N')
$Receipt = & $Artifacts project $Scratch . playkit bellback --expedition mission $File --scene viewer/bellback/examples/trail.json |
    ConvertFrom-Json
$Product = Join-Path $Scratch "taktvale-stage-playkit-edit/product-$env:TAKTVALE_STAGE_KEY"
$Zip = Join-Path $Product "dist/$($Receipt.archive)"
$Kit = (Get-Content -LiteralPath "$Product/Taktvale/kit.json" -Raw | ConvertFrom-Json).expedition
$Digest = (Get-FileHash -LiteralPath $Zip -Algorithm SHA256).Hash
if ($Receipt.installed_checks -ne $true -or $Digest -ne $Receipt.sha256 -or
    $Kit.mission -cne $Run.content -or $Kit.state -cne $Run.state -or $Kit.trace -cne $Run.trace -or
    $Kit.ticks -ne $Run.position.boundary) { throw 'Package verification failed' }
$Receipt | Select-Object archive, installed_checks, files, sha256,
    @{ Name = 'zip'; Expression = { [IO.Path]::GetRelativePath($Scratch, $Zip) } } |
    ConvertTo-Json -Compress
```

The last JSON object gives the verified ZIP's path relative to `$Scratch`.
Keep that receipt, the revision and first difference. The packager retains
the ZIP in `product-<key>/dist`. The archive includes recoverable mission
data and recorded orders. Binaries can contain local build paths. Review
the contents before sharing.

For a visual check, extract the whole ZIP into a new directory on a
Direct3D 12 machine. Run `Taktvale/Start.cmd` to watch or
`Taktvale/Play.cmd` to take control. For another
[expedition kit](play-kit.md#cooked-expedition), update the copy or
choose another file and rerun the replay and ZIP steps.

## Undo the example edit

Replaying the built-in sample leaves the copy untouched. To restore the
example working file, start in the original shell setup. This checks
the entire edited mission against the one-change example before replacing
it, and keeps the edited copy under a fresh name. Keep the directory private and stop other writers first. The ZIP and
any saves are separate. Use [workflow undo](project-workflow.md#read-a-custom-result)
to compare rebuilt products and installed files as well.

```powershell
$Source = (& $Cli --help | ConvertFrom-Json).games.frontier.file
$Expected = Get-Content -LiteralPath $Source -Raw | ConvertFrom-Json
$Expected.boss.moves[1].damage = 34
$Copy = Get-Item -LiteralPath $File -Force
if ($Copy.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint) -or
    $Copy.FullName -cne [IO.Path]::GetFullPath((Join-Path $Scratch 'mission.json'))) {
    throw 'Expected the example working copy'
}
$Current = (Read-TaktvaleMission).observed.mission
if (($Current | ConvertTo-Json -Depth 64 -Compress) -cne ($Expected | ConvertTo-Json -Depth 64 -Compress)) {
    throw 'Other edits found. Preserve this file.'
}
$Backup = Join-Path $Scratch ("edited-" + [guid]::NewGuid().ToString('N') + ".json")
Move-Item -LiteralPath $File -Destination $Backup
[IO.File]::Copy((Resolve-Path -LiteralPath $Source).ProviderPath, $File, $false)
$Restored = Read-TaktvaleMission
$Restored.expected = @{ sample = $true }
$Check = Invoke-TaktvaleProject $Restored
if ($Check.comparison.revision_changed) { throw 'Original mission not restored' }
```

## Try Alder Reach

Use the same CLI with the [Hearthstead brief](settlement-authoring.md).
The built-in sample is a different 64-input plan. Keep the original
83-input brief as `expected`. The following example changes only the last
wait. Its duration is in simulation ticks, and each wait counts as one input.

```powershell
$Original = (& $Cli --read-only project source alder-reach | ConvertFrom-Json).request.observed
$Edited = $Original | ConvertTo-Json -Depth 64 | ConvertFrom-Json
if ($Edited.brief.steps[11].advance -ne 600) { throw 'Unexpected wait' }
$Edited.brief.steps[11].advance = 720
$End = @{ outcome = 'plan_replayed'; boundary = 83 }
$Village = @{
    version = 1
    game = 'alder-reach'
    expected = $Original
    observed = $Edited
    expect = @{
        expected = $End
        observed = $End
        first_difference = @{
            kind = 'input'
            path = '/advance'
            boundary = 83
            input_index = 82
            expected = 600
            observed = 720
        }
    }
}
$Plan = Invoke-TaktvaleProject $Village
$Plan.comparison.first_input_difference | ConvertTo-Json -Compress
```

Use the [settlement kit](alder-direct.md#make-a-kit) to package a brief
or pass the same request to the [read-only MCP tools](mcp.md).

## Check a change on Linux

From the repository root with the [pinned toolchain](development.md),
use a fresh build directory outside the checkout. The shell constructs
the request in memory. The checked-in brief stays untouched.

```sh
set -eu
work=$(mktemp -d)
cargo build --locked --manifest-path action/Cargo.toml --bin taktvale --target-dir "$work"
cli="$work/debug/taktvale"
base=$(cat action/examples/hearthstead.json)
edited=$(printf '%s\n' "$base" | sed 's/"advance": 600/"advance": 720/')
test "$edited" != "$base"
"$cli" --read-only project check <<EOF
{"version":1,"game":"alder-reach",
 "expected":{"brief":$base},"observed":{"brief":$edited},
 "expect":{"expected":{"outcome":"plan_replayed","boundary":83},
           "observed":{"outcome":"plan_replayed","boundary":83},
           "first_difference":{"kind":"input","path":"/advance","boundary":83,
                               "input_index":82,"expected":600,"observed":720}}}
EOF
```

Require exit 0 and `comparison.expectation_matched` set to `true`.
For another edit, omit `expect` on the first comparison and inspect
[the differences](project-operations.md#verify-an-intended-change).
