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
