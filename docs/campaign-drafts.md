# Try a campaign before packaging it

Copy a starter with the player, edit its JSON, then inspect a result.
This path needs no imported chapters, server or open editor. Start in a
Windows x64 campaign kit or use a player built from source. The CPU
commands also run in the Linux development build.

## Make and inspect a change

Use a new folder. `road new` writes the [Low Tide](expedition-landmarks.md)
campaign, scene and a clip request. Keep your working copy outside the kit.

```powershell
$p = '.\taktvale-bellback.exe'
& $p road new '../My River'
& $p road check '../My River'
$first = @('--campaign', '../My River', '--route', 'wharf')
& $p @first plan
& $p @first inspect first-flame
& $p @first sight first-flame mark:east-bank
& $p @first clip-plan '../My River/first-flame.json'
```

1. Find `east-bank` in `scene.json` and add `"delay_ticks": 36` to its
   `signal`. Leave the shot's shift at 23. Repeat the inspection.
   The beacon should move from `active` to `waiting` at the same
   boundary. The scene digest should change. The campaign identity,
   state and trace should stay the same.
2. Move the shift to 59. Inspect again, then check the [sight
   report](expedition-sightlines.md). The beacon now has 23 elapsed
   ticks. To move the clip with the still, change the anchor in
   `first-flame.json` to `shot`. See [signal timing](expedition-signals.md).
3. Select the next chapter with
   `--campaign "../My River" --route wharf,cedars`. Try `inspect mill`.
   The rehearsal carries the depot, rewards, placement and clock
   through the wharf before loading the cedar route. Use `plan` to see
   which shots are available here.

On Windows the same arguments drive actual D3D12 captures and playback.
Use fresh output paths for each rendering.

```powershell
& $p @first shot first-flame '../Lamp.png'
& $p @first clip '../My River/first-flame.json' '../Lamp'
& $p clip-check '../Lamp'
& $p --campaign '../My River' --route wharf,cedars watch mill
```

## Change the last encounter

For an alternate finale, use `road new '../High Water' --phases`. Edit the
lighthouse mission's `boss.phases` to reserve moves for a later attack
cycle. The [High Water guide](guardian-phases.md) walks through both
transition shots and a clip. The three files follow the same handoff
process as the first starter.

## What the player reads

| Source | Meaning |
| --- | --- |
| `campaign.json` | One [campaign project](campaign-authoring.md), with the manifest and all mission templates. |
| `scene.json` | One expedition scene, including lighting, landmarks, motion and shots. |
| `first-flame.json` | An optional example clip. Only `clip` and `clip-plan` read a clip request when it is explicitly supplied. |

`road check` checks the two sources, including the map extents and
placement of every landmark. It runs the route survey. Read `paths`,
`completed_paths` and `trials` to distinguish a blocked route from a
failed attempt. A valid survey with incomplete routes returns exit
code 3. Bad input returns 2. The survey lists shot names but does not
certify visibility or the timing of every cut.

`--campaign DIR --route A,B` runs the guide from the start and selects
the final attempt. Use the comma-separated chapter IDs in play order.
A failed final attempt can be inspected. If play stops earlier, the
command reports the chapter that stopped it. A draft supplies its own
missions and scene. Do not combine it with `--save`, `--brief`,
`--project` or `--scene`. Use `--wind` for a different wind profile.

`plan`, `inspect`, `sight` and shot reports include `draft`. Its
`campaign_sha256` and `scene_sha256` identify the exact input bytes,
including whitespace. The book ID identifies the bound campaign. Draft
rehearsals leave the source folder unchanged. Each invocation rereads
the inputs and reruns the route. For many captures of a long journey,
record a practice run once and reuse its verified saves.

## Hand off for play

The source `campaign.json` contains the entire project. A running host
uses an expanded manifest and individual missions. To start a new
playable folder, import the project and point the player at the same
scene. Pass the two original files to the [kit builder](campaign-kits.md)
when ready to distribute.

```powershell
.\taktvale-party.exe campaign import '../My River/campaign.json' '../Playable'
& $p road inspect '../Playable' --scene '../My River/scene.json'
& $p road play '../Playable' '../Journey' --scene '../My River/scene.json'
```
