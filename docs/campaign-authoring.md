# Author a campaign from one document

Start with one request to a [read-only MCP server](mcp.md) or the action
CLI. Change a material cost, try the routes and hand a tested book to
a player. The server accepts JSON values. It has no campaign folder,
output path, network address or command to run.

To supply the party from a playable settlement and spend its proceeds
at home, see [Copper Wake](copper-wake.md).

## Start with a small outline

[Saltwind Watch](../action/examples/saltwind-watch.json) sends four
couriers to relight the ferry lamps. They can salvage the flooded landing
or recover signal glass in the crags. Only the second route opens the
sea gate. The [offline tool](../formats/expedition/CAMPAIGN.md#from-an-outline-to-play)
can make an editable project and a playable book from the same outline.
To test the outline and send the game in one step, use
[road build](portable-games.md#make-the-game) with a compatible player.

1. Call `taktvale_frontier_campaign_outline` with `{}`. Keep
   `campaign_outline`, including its catalog ID. [Join the pages](mcp.md)
   when the response is split. Inspect `presets` for
   terrain, cold, costs, health, attack order and time budgets.
2. Call `taktvale_frontier_campaign_compose` with
   `{"campaign_outline": ...}`. All three paths finish. Remove
   `/chapters/4/pack` in the outline and call again. The sea gate party
   freezes before lighting its hearth. Find the affected input under
   `paths[].issue.outline_pointer` and the two missing timber under
   `issue.remaining.missing`. The two routes to the beacon still work.
3. Restore the pack. Try changing the final attack cycle to
   `["ripple","crash","sweep"]`. Include `"detail":"project"` next to
   `campaign_outline` for the full, editable `campaign_project` when
   every path succeeds. Reassemble any paged output. Pass the project
   to `taktvale_frontier_campaign_check` with
   `"route":"sound,crags,narrows"` to get the last save and receipts.

The CLI equivalents are `taktvale --read-only frontier campaign outline`
and `taktvale --read-only frontier campaign compose [project]`. Supply
only the outline on stdin for the second command. The guide includes
`campaign_outline_schema`. Structural errors exit 2. A well-formed
campaign with a failed route exits 3 and omits the project.

### Outline version 1

Keep the UTF-8 request within 16,384 bytes. Use the current `catalog`
from the guide, a title and one to eight chapters. The catalog is the
existing Beacon Road campaign ID. Changing those defaults invalidates
old outlines. Keep the expanded project to preserve the exact missions.
A new catalog calls for reviewing its presets and repeating the survey.

- Each chapter needs a unique `id`, a `title`, a `map` and a `next` list.
  Use later IDs in that list. An empty list ends the journey. Every
  chapter must be reachable from the first. The existing campaign work,
  clock and placement limits also apply.
- Choose `spark`, `ford`, `quarry` or `crown` for the map. It supplies
  terrain, spawns, routes, controls, cold, recipes and placement. Use
  `region` to replace its three region indices or `seed` to change the
  world seed. Neither option rewrites the authored sites.
- `encounter` defaults to the map. It selects the guardian, weapons and
  rules. The longer of the two tick budgets applies. Set `health` to
  override the guardian's starting HP. For a [custom guardian](encounter-authoring.md)
  use a named entry from `encounters`. For a catalog encounter, `shift` enables
  [phase rules](guardian-phases.md). Set `at_hp` between 1 and starting
  HP minus one. Give `cycle` one to sixteen attacks by name. The opening
  follows the encounter's move order. The change takes effect at attack
  selection. Use a custom guardian or the expanded project for more phases.
- `first_tick` defaults to `"0"`. Each `travel_ticks` defaults to zero
  and must be zero at the start. The party pays `fare` and withdraws its
  `pack` from the shared `depot` before departure. A delivery brings
  back supplies and earns the chapter's `bounty`. Each omitted stock
  defaults to zero. When present, give all three integer counts
  (`timber`, `stone`, `berries`) in 0 through 99.

### Lay out a valley

Take `valley_outline` from the same outline tool and send it back as
`campaign_outline`. [The Reedglass Run](../action/examples/reedglass.json)
uses two landscapes for three chapters. After the ferry, the party can
take the spillway or return to the same landing with a different guardian.
Each chapter starts a fresh mission. The depot and campaign clock carry
over. The [trial command](../formats/expedition/CAMPAIGN.md#test-a-valley)
can reproduce a failed branch on the field atlas.

Add a named entry to `valleys` and refer to it with a chapter's `valley`.
Use each entry at least once. Keep `map` for its placement, radius, herd,
seed, clock, recipes and encounter defaults. The layout replaces sites,
terrain features, spawns and routes, and clears preset input overrides.
The campaign ID covers the resulting missions. Renaming a layout and
updating its references preserves that ID.

- Use local integer metres `[x,z]` for every `at`. Both axes run from
  `-64 * radius` through `64 * (radius + 1) - 1`. Check `presets` for the
  radius. Keep the 16 m half-extent of the court inside those bounds.
- Set the river's nominal `river_z` and `half_width` (1–18 m). The channel
  bends and repeats every 192 m. Add up to 16 hills with a `radius` of
  2–96 m and a `rise_cm` between −1500 and 2500.
- Give each site a unique `id`, a `kind` and an `at`. Include one each of
  `forge`, `hearth`, `den` and `beacon`. Fill the remaining slots up to
  48 with `timber`, `stone`, `berries` or `post`. Use up to 96 solid props
  (`pine`, `maple`, `boulder` or `lantern`). Space sites at least 4 m
  apart and keep props at least 3 m from sites. Every other site and prop
  must differ from the den by at least 19 m along X or Z.
- Give each of the four `party` members a clear spawn and a list of site
  IDs in `via`. Each member follows their own list, then the shared
  `together` list at their own pace. The two lists can contain up to
  30 stops per person in total. The compiler appends the den and beacon
  automatically. Avoid both endpoints in either list.
- To tune the trip, set `chill_ticks` (15–600) or supply both `costs.gear`
  and `costs.fire`. Each price is `[timber,stone]` in 0–99 with at least
  one nonzero amount. These values apply wherever the layout is used.

Try moving the maple at `/valleys/1/props/7/at` to `[26,7]`. The validator
reports `site_overlap` at that path because it crowds the quartz deposit.
Restore `[24,9]` and shorten `/valleys/1/chill_ticks` from 40 to 30.
The weir party freezes on the way back. The ferry branch still finishes.
These are guided outcomes. Players can take other routes.

The [Reedglass scene](../viewer/bellback/examples/reedglass.json)
binds four props to the traveler's actions. On `lanterns`, shoot
`the-ferry` on the way to the trees, `glass` after forging and `willow`
as the lighthouse lights up above the camp. On `lanterns,weir`, try
`the-weir`, `crossing`, `waterline` and `first-hit`. Capture the last
approach to the beacon with `home` on `lanterns,haven`. The two source
files remain independent. See the [offline commands](../formats/expedition/CAMPAIGN.md#test-a-valley).

## Make one branch expensive

1. Call `taktvale_frontier_campaign_sample` with `{}`. Keep
   `campaign_project` from the result. If the tool returns a page, read
   the remaining pages and reassemble the JSON before editing.
2. Pass `{"campaign_project": ...}` to `taktvale_frontier_campaign_check`.
   The sample has two complete paths. Read the last chapter of each
   `paths[].path`, the depot, rewards and decimal `world_tick`.
3. Set `/campaign/chapters/2/pack/stone` to 3 in the project. Run the
   check again. The high quarry needs one more stone. The ford remains
   open. The error result carries the failed path and missing amount.
   The chapter pointer in the issue is relative to `campaign.json`.
4. Set `/campaign/chapters/0/bounty/stone` to 3. Check again. Include
   `"route":"spark,quarry,crown"` with the revised document to play that
   branch. Check `complete`, the three delivery receipts, all four reward
   counts and the final `head`. Keep the revised project separately.
5. Pass the last `world_save` to `taktvale_frontier_world_resume` or use its
   `expedition` with [the combat inspection tools](emberford.md#explain-a-recorded-decision).
   Shorten the route to stop at an earlier chapter.
   To change the encounter itself, edit the template whose `chapter`
   matches that leg and check again.

A check with no route uses the [all-path survey](expedition-campaigns.md#change-the-cost-of-a-journey).
It simulates each reachable mission at most once and propagates supplies
down each branch. A route check starts from a new depot, applies the real
dispatch for each departure and replays every delivery before spending.
The last attempt is available even on defeat. A successful prefix can have
`complete: false`. A locked chapter or insufficient stock is an invalid
request for a specific route. Use the survey to diagnose shortfalls.

## Copy to a game

The installed party tool imports and exports source documents. The
development tool can inspect the same document on standard input. These
commands run from a directory containing both binaries using PowerShell 7
and UTF-8. Keep 64-bit game times as strings.

```powershell
.\taktvale-party.exe campaign new First
.\taktvale-party.exe campaign export First Road.json
$game = Get-Content -Raw -LiteralPath Road.json | ConvertFrom-Json -Depth 100
$game.campaign.chapters[2].pack.stone = 3
$game.campaign.chapters[0].bounty.stone = 3
$game | ConvertTo-Json -Depth 100 | Out-File -NoClobber -Encoding utf8NoBOM Revised.json
Get-Content -Raw Revised.json | .\taktvale.exe --read-only frontier campaign check
Get-Content -Raw Revised.json | .\taktvale.exe --read-only frontier campaign check spark,quarry,crown
.\taktvale-party.exe campaign import Revised.json Revised
.\taktvale-party.exe campaign check Revised
.\taktvale-party.exe campaign run Revised spark,quarry,crown Ledger
```

Compare the final `head` and `Ledger/leg-crown/save.json` with the route
result. With the [Windows player](beacon-road.md), use the new directory
as the project in `road play`, `road drill` or `road preview`. The engine
uses its existing mission and expedition rendering limits. A headless
success says nothing about camera visibility. No editor is required.
[Package your own expedition](campaign-kits.md) to share a playable ZIP.

## Source and limits

Use `taktvale_frontier_campaign_schema` or
`taktvale --read-only frontier campaign schema` for limits. The CLI
equivalent of the first call is `frontier campaign sample`. Export or
save the inner project alone.

- Version 1 contains `campaign`, the existing manifest, and `missions`,
  one `{chapter, mission}` entry per chapter. A mission must be an
  undeployed format 1 template. Both existing rules versions remain
  readable. Entries bind by chapter ID. Manifest order determines the
  canonical output. Files have engine-generated names.
- A semantic error in one mission can return an `error.field` pointer
  such as `/missions/1/mission`. It refers to the supplied ordering.
  A project-wide parse or work limit error need not identify a field.
- Import validates the whole graph, clocks, anchors, templates and work
  bounds before creating a new directory. It publishes the chapter files
  first and the manifest last. Export requires a new file. Keep the
  original on an I/O error and choose a fresh target to retry.
- Extra whitespace counts against the byte budget on stdin and in files.
  A protocol frame includes the method, request ID and argument wrapper.
  Use the CLI for a project that fits the project limit but exceeds the
  MCP frame budget.
- A changed source identity requires a new journey. Export includes no
  saves, credentials or machine paths. Use [campaign progress](expedition-campaigns.md)
  to continue with the same book.
