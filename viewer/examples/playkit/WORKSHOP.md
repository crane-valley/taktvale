# Fix a blade that clips the shell

Cold Signal ends with one point of guardian health left. The red
traveler swings on time but hits the shell. Can you reach the crown
without moving the traveler, changing the damage rules or making
the other players take a different action?

Use the extracted folder on Windows x64. All four players' inputs,
the starting mission, the edited mission and both recordings are here.
You can change the attack offline with a text editor and the included
command-line tool.

## See the same moment twice

1. Run `Before.cmd`. The player starts at boundary 965, immediately
   after input 964. Look for a shell strike worth 21. Use Space to
   resume. Close the window before the next run.
2. Run `After.cmd`. The corrected strike deals 42 to the crown.
   The same 1,624 inputs now take the party all the way home.
3. Open `Lesson/result/index.html` to inspect sample 1 in both
   trajectories. Its height moved from 3,388 to 3,389 integer units.
   One unit is 1/4096 meter. Use the numbers to distinguish the two
   heights. At this distance the lines appear to coincide.
4. Run `Play Repair.cmd` to take control of the red traveler before
   contact. This creates a new recording. Your inputs can change
   the outcome. [START-HERE.md](START-HERE.md) covers the controls,
   co-op and other scenes.

## Make an edit

Back up `Lesson/project/strike.json` or work in a copy of the extracted
folder. The `offsets` entry in that file selects active sample 1 of
each heavy swing. Its three components are right, up and forward.
To try the lower path, change `[0, 1, 0]` to `[0, 0, 0]`. Save the
file and run `Try Blade.cmd`. Restore `[0, 1, 0]` and try it again.

Each run writes a new `Blade-…` directory and opens the edited
recording. Open its `index.html` to inspect both paths or use
`report.json` to check the change in a script. Before and After
always play the supplied examples.

## Run the experiment from an agent

From the extracted folder in PowerShell 7, use a fresh directory
for every command that produces files.

```powershell
$test = "Repair-" + [guid]::NewGuid()
$answer = .\taktvale-strike.exe aim 965 0 crown $test Lesson/result/before.json |
    ConvertFrom-Json -Depth 60
if ($LASTEXITCODE -or !$answer.ok) { throw $answer.error }
$answer.proposal | Select-Object attack, sample, height, by, legal_choices
$answer.confirmed.candidate
$replay = "$test/result/after.json"
$hit = .\taktvale-bellback.exe --scene fighters.json --save $replay inspect 965 |
    ConvertFrom-Json -Depth 80
if ($LASTEXITCODE) { throw 'Cannot inspect the recording' }
$hit.impacts
.\taktvale-bellback.exe --scene fighters.json --save $replay zones 965 "$test/zones.png"
```

To change a new project, edit `$test/project/strike.json`, then bake
it into a fresh directory.

```powershell
$run = "Edit-" + [guid]::NewGuid()
$report = .\taktvale-strike.exe bake "$test/project" $run | ConvertFrom-Json -Depth 60
if ($LASTEXITCODE -or !$report.ok) { throw $report.error }
$report.comparison.after | Select-Object boundary, stage, guardian_hp
.\taktvale-bellback.exe --save "$run/after.json" --scene fighters.json watch 965
```

The aiming tool can only move one blade sample vertically. It preserves
earlier collision decisions and checks other actors at the selected
input. If no height works, read the error before choosing another sample.
A new contact can change later hits by any player using this weapon.
Use the result recording for a comparison on the same commands. Use
its `guide.json` to start a fresh mission with the edited weapon.

## Change the route outcome with a single blade sample

Start with the Cinder Bend reference. Red and blue both hit at
boundary 917. At the lower of two adjacent blade heights, red hits
the shell for 21 damage and blue hits it for 13. Raise red's blade
by one integer unit (1/4096 m). Red now hits the crown for 42.
Blue's 13 damage is unchanged. Keep the attack window, the four
routes, cameras and goals.

Run from the extracted Taktvale folder with PowerShell 7 and fresh
output names. These checks use the CPU.

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$tool = '.\taktvale-strike.exe'
$game = '.\taktvale-bellback.exe'
& $tool edge heavy Edge 'Cinder Bend/Reference/save.json' | Out-Null
$held = & $tool bake Edge/outside Lower | ConvertFrom-Json -Depth 100
$slow = & $game project weapon 'Cinder Bend/Source' Lower Miss | ConvertFrom-Json -Depth 100
$fix = & $tool aim 917 0 crown Repair Miss/save.json | ConvertFrom-Json -Depth 100
$fast = & $game project weapon Miss Repair/result Adjusted | ConvertFrom-Json -Depth 100
& $game project verify Adjusted | Out-Null
$held.comparison.after | Select-Object boundary, stage, guardian_hp
$slow.take.expedition_end
$fix.proposal | Select-Object sample, by
$fast.take.expedition_end
```

The fixed recording in `Lower/after.json` stops at boundary 1663 with
14 guardian HP left. The new guide in `Miss` continues choosing
commands and delivers at 1701. The correction from 3388 to 3389 at
sample 1 restores delivery at 1663. To repeat an edit, give the tool
the new project's `save.json` and choose fresh output directories.

Compare `Miss/index.html`, `Adjusted/index.html` and the two blade paths
in `Repair/result/index.html`. Use the player to review the same moment
or play with the edited weapon.

```powershell
foreach ($take in 'Miss','Adjusted') {
    $frame = & $game --project $take inspect first-hit | ConvertFrom-Json -Depth 100
    $frame.checks | Where-Object result -eq hit | ForEach-Object {
        $_.candidate | Select-Object attacker, zone, damage
    }
    & $game --project $take hud 1663 "$take-Delivery.png" | Out-Null
}
& $game --project Adjusted play MyTrip.json
```

The report on stdout includes `weapon.fixed_inputs` for the controlled
comparison. Each new project also has its own independent, reproducible
`report.json` for the guide. Both use exact decimal world clocks.
