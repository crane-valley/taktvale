# The Beacon Road

Light a string of beacons with a four-person crew. The first delivery
opens two roads. Take lumber across the drowned ford or bring stone to
the high quarry. Both lead to the northern crown.

Extract the entire ZIP into a writable folder on a Windows x64 machine
with Direct3D 12. Run `Start.cmd`. The default scene uses 1280 by 720 at
up to 30 frames per second. In the camp, the view rests between changes.

## At the supply camp

- Use Left and Right to browse open roads. Compare the fare spent on
  travel, the pack taken from storage, and the bounty for delivery. The
  last row shows what stays at home or what you still need.
- Press Enter to take a seat. You start paused. Or press G to let the
  guide play all four seats until the party returns. You can still take
  control at any time.
- Only a delivered seal spends the fare and settles the pack. Unused
  supplies and the bounty go into storage. A failed trip returns you to
  camp with the same supplies. Choose again to retry.

## On the trail

Use WASD to move. Drag with the left mouse button to turn the camera and
scroll to zoom. Approach the marked site and use E to gather, forge gear,
light the fire or deliver. Q eats a berry. In battle use J and K for light
and heavy attacks, Shift to dodge and Space to jump. Tab pauses, G toggles
the guide and H toggles hints. Three companions choose their own moves.

## Leave and resume

Press Escape or close the window normally. Open the new `Journey-...`
folder next to `Start.cmd` and double-click `Resume.cmd` there. On the
board, Enter or G continues a held expedition at its saved boundary.
Each run creates another folder next to the original. Keep the folders
beside this kit. Resume twice from the same fork to try both roads.

Each completed attempt has its own start, save, report and progress.
If a session ended abnormally, use a completed attempt's progress with
the command below. An unfinished expedition requires a normal exit to
save. Keep a copy of the original project when editing an existing run.

## For a coding agent

From the kit folder, run these commands in a terminal. Choose fresh
output paths every time. Commands print JSON.

```powershell
.\taktvale-party.exe campaign check "The Beacon Road"
.\taktvale-bellback.exe road preview "The Beacon Road" Camp.png --scene trail.json
.\taktvale-bellback.exe road practice "The Beacon Road" spark Branch
.\taktvale-bellback.exe road inspect "The Beacon Road" --resume Branch
.\taktvale-bellback.exe road play "The Beacon Road" Try --from Branch\progress.json --select quarry --scene trail.json
```

The check tries every continuation with the default crew. The practice
command plays through the same controls without opening a window. Edit
the campaign and the named mission files in `The Beacon Road`, then check
again. A change to the book requires a new playthrough. The scene is a
separate presentation file. A changed view can reuse existing journals.

The interactive game controls one local seat. Use the party executable
separately to host or join an expedition. These files are replayable
local records and can be freely copied.
