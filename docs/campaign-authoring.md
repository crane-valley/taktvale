# Author a campaign from one document

Start with one request to a [read-only MCP server](mcp.md) or the action
CLI. Change a material cost, try the routes and hand a tested book to
a player. The server accepts JSON values. It has no campaign folder,
output path, network address or command to run.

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
