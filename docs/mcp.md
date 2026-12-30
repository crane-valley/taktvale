# Local MCP tools for the action sample

Build the [Rust action CLI](action.md#run-and-inspect). Configure your MCP host to launch the absolute path to the development executable with one argument, `mcp`. Set its working directory to a private project folder you control. The server uses that directory for [failure artifacts](failures.md) and [wind-up history](windup.md). Use the same working directory for CLI checks.

| Host setting | Windows example | Linux example |
| --- | --- | --- |
| Executable | `C:\Tools\taktvale.exe` | `/home/dev/bin/taktvale` |
| Arguments | `["mcp"]` | `["mcp"]` |
| Working directory | `C:\Projects\crossfire` | `/home/dev/crossfire` |

The process needs no model account, network listener or project configuration file. Keep this interface out of player builds and servers. The host controls the executable, working directory and startup arguments. Protect those settings from agent edits. As with the CLI, use a trusted directory with cooperating writers.

For one read-only workflow across Emberford and Alder Reach, launch with
`["mcp", "--projects"]`. Follow `nextCursor` on `tools/list` to discover
[project source, schema, check and inspect](project-operations.md#local-mcp). This mode
accepts inline inputs only and rejects write grants. The catalog below
describes the default `mcp` session.

For a closed local store, [start a separate session](project-recovery.md#local-mcp)
with `["mcp", "--project-store", "DIR"]`. Its tools can verify the selected
prefix and preview the remaining work. A write attempt requires the host
to restart it with `--allow-project-write ID`. Neither the standard tools
nor the inline project catalog accept this permission.

## First playtest

1. Call `taktvale_playtest` with `{}`. Check for `status: "ok"` and read the returned scenario and trace. Crossfire starts with empty player inputs for this operation.
2. Call `taktvale_run` with the returned scenario as the `scenario` argument. This runs the accepted inputs without searching.
3. Call `taktvale_compare` with a `pair` containing the first trace as `expected` and the run result as `observed`. Expect `classification: "identical"` and `goals_equal: true`.
4. Repeat the [CLI replay](playtest.md#repeat-a-result-without-the-search) independently. Try `{"limit":1}` on the playtest tool to check how the host displays an incomplete search.

## Tool arguments

Use `tools/list` for input schemas. Resolve local [JSON Schema references](https://json-schema.org/understanding-json-schema/structuring#defs) against each tool's `inputSchema`. Mission documents share one definition for light and heavy weapons. The adapter maps each tool to the [same command definitions](../action/src/commands.rs) and invokes the CLI handler in process. Arguments are JSON values. Omit optional fields instead of sending null.

| Tool | Arguments |
| --- | --- |
| `taktvale_schema`, `taktvale_sample` | None. Discover the API and retrieve the scripted sample. |
| `taktvale_run`, `taktvale_inspect` | Optional `scenario` defaults to scripted Crossfire. Inspect also requires a zero-based `tick`. |
| `taktvale_checkpoint` | Required `tick` from zero through the scenario length. Optional `scenario` defaults to Crossfire. |
| `taktvale_resume` | Pass the complete [checkpoint response](saves.md) as `save`. Both tools work in read-only mode. |
| `taktvale_session` | Optional [delivery script](session.md) as `script`. Defaults to the two-player reconnect example. |
| `taktvale_audit` | Required `capture` from the [session lab](session-lab.md#acknowledgements-and-effect-captures). Locate the first wrong confirmed effect. |
| `taktvale_crossing_sample`, `taktvale_crossing_schema` | Read the [Timber Crossing](timber-crossing.md) plan and limits. Ask the sample tool for `{"variant":"hearth"}` to try [cold and fuel](timber-crossing.md#keep-the-camp-warm) or `{"variant":"cedar"}` for [timber delivery](timber-crossing.md#carry-timber-to-camp). |
| `taktvale_crossing_brief`, `taktvale_crossing_compose` | [Assign seats to jobs](timber-crossing.md#assign-jobs-and-generate-a-guide). Call the first with no arguments. Edit the returned `crossing_brief` and pass just that field to the second. Check `composition.problem` and `audit.unmet` on status `incomplete`. Reuse the generated `crossing` with the survey, replay or recording tools. |
| `taktvale_crossing_survey`, `taktvale_crossing_survey_take` | [Map actual paths and interaction distances](timber-crossing.md#map-the-actual-routes) through boundary `tick`. Supply optional `crossing` for a guide or required `crossing_take` for a recording. Read all pages for long tracks. Both return JSON only. Use the dedicated player for SVG output. |
| `taktvale_crossing_handoff` | [Find loaded carriers](crossing-ownership.md#find-a-transfer) at input `tick`. Send `{"tick":0}` for the Cedar Run index. Follow `index.first_loaded` to see the transfer. Optional `crossing_handoff` contains `placement` and a `recording` (plan or take). |
| `taktvale_crossing_audit`, `taktvale_crossing_audit_take` | [Check goals and locate a failure](timber-crossing.md#diagnose-a-guide-or-take). Supply an optional `crossing` for the entire guide or a required `crossing_take` for just the accepted turns. Inspect `complete` and `audit.unmet` even on status `incomplete`. Ask the sample tool for `{"variant":"frostbank"}` to try the project guide. |
| `taktvale_crossing_run`, `taktvale_crossing_inspect` | Supply an optional `crossing` and add `tick` for inspection. See claims, contacts and the creature's decision. |
| `taktvale_crossing_checkpoint`, `taktvale_crossing_resume` | Use a boundary `tick` with an optional `crossing`. Return the entire `save` object as `crossing_save` to verify and finish the recording. |
| `taktvale_crossing_record`, `taktvale_crossing_playback` | Record to `tick` with an optional `crossing`. Pass the entire [take](timber-crossing.md#record-and-replay-a-take) as `crossing_take` with `tick` to inspect it. |
| `taktvale_crossing_extend`, `taktvale_crossing_retake` | Supply `crossing_extension` with a `take` and four-seat `steps`, or `crossing_edit` with a `take` and edited `crossing`. Check the input digest and first changed outcome. |
| `taktvale_crossing_compare` | Supply `crossings.expected` and `crossings.observed`. Check plan identity and the first differing turn. |
| `taktvale_frontier_campaign_outline`, `taktvale_frontier_campaign_compose` | [Design a short adventure](campaign-authoring.md#start-with-a-small-outline). Send `campaign_outline` to survey the routes. For [custom terrain](campaign-authoring.md#lay-out-a-valley), use `valley_outline` as the value of `campaign_outline`. For [named attacks](encounter-authoring.md), use `hunt_outline` in the same field. Include `"detail":"project"` to keep the full project on success. |
| `taktvale_frontier_campaign_sample`, `taktvale_frontier_campaign_schema`, `taktvale_frontier_campaign_check` | [Edit a branching campaign](campaign-authoring.md). Supply `campaign_project` to inspect every path. Include a comma-separated `route` to replay those deliveries and return the last `world_save`. |
| `taktvale_frontier_sample`, `taktvale_frontier_schema` | Get the [Emberford mission](emberford.md), map and controller schemas and resource limits. |
| `taktvale_frontier_brief`, `taktvale_frontier_compose` | Start with the [Cold Signal brief](emberford.md#direct-a-fight-and-the-return-trip). Send `expedition_brief` with `mission` and `sheet`. Check `resolved`, `compiled` and `won`. Pass `save.mission` to a new expedition or `save` as `expedition` for resume. |
| `taktvale_frontier_run`, `taktvale_frontier_inspect` | Supply an optional `mission` and add `tick` for inspection. Check the next goal, material shortfalls and combat contacts. |
| `taktvale_frontier_checkpoint`, `taktvale_frontier_resume` | Supply a boundary `tick` and optional `mission`. Pass the returned `save` object as `expedition` to verify the inputs and finish the route. |
| `taktvale_frontier_world_handoff` | Verify the full `world_save` and inspect the [regional handoff](expedition-handoff.md) at an optional resulting `boundary`. Only a crossing returns a transfer receipt. The tool cannot publish it. |
| `taktvale_frontier_world_schema`, `taktvale_frontier_world_checkpoint`, `taktvale_frontier_world_resume` | Get the [world checkpoint](world-checkpoint.md) schemas. Omit `placement` for the sample or pass `anchor`, `first_tick` and `expedition` inside it. Send the resulting `world_save` with an optional local `boundary` to verify and continue. |
| `taktvale_frontier_explain`, `taktvale_frontier_profile` | Pass a recorded `expedition` and the displayed `boundary`. Inspect [attack windows and dodge attempts](emberford.md#explain-a-recorded-decision) on the preceding input. Profile adds up to 17 CPU timings. |
| `taktvale_frontier_evade` | Send a verified `expedition`, post-hit `boundary` and `slot` (0–3). Read all pages before inspecting the [dodge trials](emberford.md#find-a-dodge-in-a-recording), `selected` index and exact `changes`. Only a verified escape returns a non-null `save`. |
| `taktvale_frontier_compare` | Supply `missions.expected` and `missions.observed`. Locate the first changed field, input, event and party boundary. |
| `taktvale_wilds_schema`, `taktvale_wilds_sample` | Get [Ridgewater](ridgewater.md) limits, a world plan and a first region query. |
| `taktvale_wilds_run`, `taktvale_wilds_query` | Run an optional `world` plan or submit a `query` for one region. Pass the last `revision` as `query.since` for upserts and removals. |
| `taktvale_camp_sample`, `taktvale_camp_schema` | Get the [Alder Reach](alder-reach.md) map, recipes, operation sequence and limits. |
| `taktvale_camp_brief`, `taktvale_camp_compose` | Get the [Hearthstead brief](settlement-authoring.md). Pass `camp_brief` to produce a checked plan with input ranges or diagnose the first blocked step. `taktvale_camp_brief` also describes [extensions](village-extension.md) with `camp_extension` and `extension_schema`. Only the separate host CLI opens local saves. |
| `taktvale_camp_run`, `taktvale_camp_inspect` | Optional `plan` selects an in-memory replay. Inspect requires a zero-based input `index`. Check receipts, region ownership, inventory and material balance. |
| `taktvale_hunt_sample`, `taktvale_hunt_schema` | Read the [Bellback encounter](bellback.md) and its attack paths. |
| `taktvale_hunt_run`, `taktvale_hunt_profile` | Omit `encounter` for the example. A [phase plan](guardian-phases.md) adds per-phase move counts. Profile compares two traces and lists up to 16 slow ticks. |
| `taktvale_hunt_inspect` | Supply `tick` and optionally `encounter`. Check animation samples, candidates, accepted strikes and rewards. |
| `taktvale_room3_sample`, `taktvale_room3_schema` | Get the [Lantern Tor](lantern-tor.md) scene and field limits. |
| `taktvale_room3_place` | [Translate and replay a room](lantern-tor.md#place-a-room-in-the-world). Set absolute integer spawn `x`, `y`, `z` in 1/4096 m. Optional `first_tick` is an unsigned decimal string, default `"0"`. Omit `scene` for Lantern Tor. |
| `taktvale_room3_run`, `taktvale_room3_inspect` | Optional `scene` defaults to Lantern Tor. Inspect requires a zero-based `tick`. |
| `taktvale_room3_compare` | Pass two scenes under `scenes.expected` and `scenes.observed`. |
| `taktvale_playtest` | Optional `scenario` and `limit`. See [search bounds](playtest.md). |
| `taktvale_compare` | `pair` with two complete [run results](action.md#compare-two-runs). |
| `taktvale_reduce` | A failing `scenario` and optional attempt `limit`. |
| `taktvale_save` | A reviewed artifact `id` and full reduce response as `report`. |
| `taktvale_replay` | An artifact `id` and optional boolean `original`. |
| `taktvale_windup_show`, `taktvale_windup_run` | Show takes no arguments. Run optionally takes a retained `version`. |
| `taktvale_windup_preview` | An `actor` label and integer `ticks`. |
| `taktvale_windup_undo` | An `actor` and current edit `revision`. Returns a preview only. |
| `taktvale_windup_apply` | A reviewed edit or undo `id` and the full `preview`. |
| `taktvale_page` | Use `page.revision` as `revision` and `page.next_offset` as the next byte `offset`. |

## Approve one proposed write

By default, both publication tools return `refused` with `write_denied`. Use `taktvale --read-only` before a regular CLI command to exercise the same policy. Direct CLI commands such as `taktvale save ID` continue to authorize their explicit write.

Review the complete report or preview outside the agent. If approved, restart the host's subprocess in the same directory with **one** of the following argument lists, substituting the exact 64-character lowercase hexadecimal ID.

- `["mcp", "--allow-save", "ID"]` authorizes saving that artifact.
- `["mcp", "--allow-apply", "ID"]` authorizes publishing that edit or undo.

Send the original object and its ID to the corresponding tool. The server checks the operation and ID before dispatching the write. Normal integrity checks, no-overwrite rules and revision checks still apply. Undo requires fresh approval of its own preview ID. Restore read-only startup after use. An actor label grants no permissions. No tool accepts a project path, shell command or new grant.

## Transport and results

The server implements the MCP [2025-11-25 lifecycle](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle), [stdio transport](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports) and [tools](https://modelcontextprotocol.io/specification/2025-11-25/server/tools). It handles one request at a time, supports ping and exits at EOF. It advertises only tools. Send one UTF-8 JSON-RPC object per line, including a final LF. The input limit is 1,048,576 bytes per line including its terminator. Use unique integer or string IDs, with strings up to 1,024 UTF-8 bytes. The ordinary command byte limits apply to the compact JSON document extracted from the arguments.

A minimal client sends the following messages in order, waiting for the initialization response before sending the notification.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"local-check","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"taktvale_playtest","arguments":{}}}
```

Read `result.structuredContent` or parse the JSON in the text content. The API status distinguishes `ok`, `invalid`, `failed`, `refused`, `incomplete` and `error`. All except `ok` set `isError`. Malformed frames and unknown methods or tools produce protocol errors. Only protocol messages go to standard output.

Results over 16,384 bytes return a first fragment under `page`, retaining the API and status. Append each decoded `page.json` string in order. While `truncated` is true, call `taktvale_page` with the same `revision` and set `offset` to the returned `next_offset`. The final `next_offset` is null. Check the assembled UTF-8 byte count against `total_bytes` and its SHA-256 against `revision` before parsing. The assembled object equals the compact CLI result without the trailing LF.

The server and [trial client](project-operations.md#local-mcp) cap the compact result at 4 MiB. An oversized result clears the previous snapshot and returns `status: "error"`, `error.code: "result_limit"` and the original `command_status`. A write may already have completed. Never retry a write automatically. Verify the selected state through the appropriate read or recovery operation.

One session retains only its most recent large result. Small calls leave it intact. A different large result or a restart invalidates the previous revision. On `stale_page`, discard the partial result and repeat the original read. Page retrieval never reruns gameplay or rereads a changing history.
