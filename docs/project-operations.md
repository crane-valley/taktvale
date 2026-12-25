# Inspect two games with the same client

[Engine foundation](engine-foundation.md#shared-operations-for-agents) · [Emberford](emberford.md) · [Alder Reach](alder-reach.md) · [Local MCP](mcp.md)

Use the [action CLI](action.md#run-and-inspect) to check a closed input
document or inspect the first boundary affected by a change. The two
operations run in memory. They accept no paths, code, connection settings,
write grants or storage handles. No editor, renderer or running host is
required. Keep the source project and any live writer separate.

For a single-game deployment, the [dedicated readers](product-boundaries.md#check-one-game) accept the same v1 documents and use the same replay code. Keep the full CLI for discovery, MCP and authorized writes.

## Try both games

The following commands use a shell with `taktvale` on the path.
They send the same versioned request to the same binary.

```bash
taktvale --read-only project schema
for game in emberford alder-reach; do
  request=$(printf '{"version":1,"game":"%s","observed":{"sample":true}}' "$game")
  printf '%s\n' "$request" | taktvale --read-only project check
  printf '%s\n' "$request" | taktvale --read-only project inspect 6
done
```

In PowerShell 7, collect the positions from both games in one loop.

```powershell
foreach ($game in 'emberford', 'alder-reach') {
    $request = @{version = 1; game = $game; observed = @{sample = $true}}
    $json = $request | ConvertTo-Json -Depth 8 -Compress
    $reply = $json | taktvale --read-only project inspect 6 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw "$game failed at boundary 6" }
    $reply | Select-Object game, status, @{Name='position'; Expression={$_.observed.position}}
}
```

`check` replays the entire supplied source. The built-in expedition wins
after 3,518 inputs. The settlement applies 64 inputs. `inspect N` stops
after N inputs. At zero it returns the initial state and a null
`transition`. At six the transition contains input index 5 and its
events or settlement reply. The older `frontier inspect 5` and
`camp inspect 5` commands select that input by index.

## Compare an edit

Supply `expected` and `observed` in the same request. Each side has one
source key. This example changes the second instruction of an Alder Reach
brief. Pipe the JSON to `taktvale --read-only project check`.

```json
{
  "version": 1,
  "game": "alder-reach",
  "expected": { "brief": { "version": 1, "steps": [{"advance":2},{"advance":1}] } },
  "observed": { "brief": { "version": 1, "steps": [{"advance":2},{"advance":2}] } }
}
```

Expect exit 3 with input index 1, boundary 2 and path `/advance`.
`comparison.first_difference` identifies the first affected
boundary, the preceding input index, the kind of change, a path within
that value and the values on each side. An initial difference has
`boundary: 0` and a null input index. At a shared boundary the comparison
checks the input, events and native state in that order. It keeps the
first difference even if a later step converges. The returned views are
at the end of the requested replay. To see the change itself, resubmit
the same document to `project inspect` with the reported boundary.

To see an event change in Emberford, start from the `mission` in
`frontier sample`. Set `costs.gear[0]` to 99 in the observed mission
and use `{"sample":true}` for the expected source. Inspecting boundary
377 shows changed content with no replay difference. At 378 the same
input changes `/actions/0/effect` from `forged` to `shortage`.

The comparison uses the events that the replay exposes. An internal
attack-start marker can differ while both public event lists are empty.
The [combat test](../action/tests/cli/mcp/projects.rs) issues a dodge
at index 901 and a heavy attack at 917. Raising the stamina cost to 100
changes `/battle/members/0/stamina` from 45 to 78 at boundary 918.
Both sides have the same input and the same public events.

`comparison.through` is the last boundary available on both sides.
`unavailable` names the short side and the **first missing** boundary.
No input is inferred after a checkpoint or plan ends. Inspecting beyond
both sources can report `both`. A known difference takes precedence
over a later missing boundary. When both sources end at the same position,
`check` compares through that position.

## Input and result contract

Read `project schema` for the JSON Schema, source byte limits and boundary
limits. Send UTF-8 JSON on stdin. The outer document may contain only
`version`, `game`, `observed` and optional `expected`. Each side may select
`{"sample":true}` or one of the following sources.

| Game | Source key | Value |
| --- | --- | --- |
| `emberford` | `mission` | The `mission` from `frontier sample` or an edited mission with absolute controls |
| `emberford` | `brief` | The `expedition_brief` from `frontier brief` or an object containing `mission` and `sheet` from a project's `mission.json` and `cues.json` |
| `emberford` | `save` | The `save` from `frontier checkpoint` or `frontier compose`, including all four recorded lanes |
| `emberford` | `world_save` | A complete [world checkpoint](world-checkpoint.md) with its anchor, clock spans and underlying expedition |
| `alder-reach` | `plan` | The `plan` from `camp sample` or `camp compose`, including the map and input stream |
| `alder-reach` | `brief` | A `camp_brief` with steps and an optional map, as returned by `camp brief` |

Both brief compilers run their native validation before inspection.
Every supplied save must verify to its end even for `inspect 0`.
An invalid suffix invalidates the entire request. Supply only the game
data from a project. Camera plans, scene files, wind settings and other
presentation assets are outside this check.

Read the following fields on each side.

* `revision` identifies the submitted source after sample expansion.
  It is SHA-256 of the compact sorted-key JSON tuple
  `["taktvale-project-1",game,source_key,value]`. Whitespace and object key
  order have no effect. `rules` and `content` give the native rule version
  and resolved mission or map digest. A change to source or content can
  leave a prefix unaffected. Check the corresponding comparison flags
  separately from the first replay difference.
* `position.boundary` counts applied inputs, starting at `oldest: 0`.
  `at_end` refers to this source. In Emberford a `tick` advances once per
  input even when the valley clock pauses. World saves also supply
  `position.placement` with the anchor, first tick and current world tick.
  Both ticks are exact decimal strings. Two placed saves also compare
  placement at zero. With only one placed source, `placement_compared` is
  false and the comparison covers the local expedition.
* Alder Reach uses an `input_cursor`. One input may advance several
  simulation ticks or none. `view.tick` gives the settlement clock.
  A replayed refusal is a valid reply. Inspect `transition.events` for
  its status and receipts.
* `state` and `trace` are the original state and history digests.
  `view` is the native observation. `work.inputs` counts replay steps on
  this side. `work.save_verified_inputs` counts the verified expedition
  tape, including a tape compiled from cues. These counts exclude
  compilation work and do not estimate CPU time.
* `outcome` distinguishes an inspected `prefix`, a `verified_checkpoint`,
  a completed `plan_replayed` and mission outcomes `won`, `frozen` or
  `unfinished`. Checking a save verifies its recorded prefix. Checking
  a mission or expedition brief also tests completion.

| Exit | Status | Interpretation |
| --- | --- | --- |
| 0 | `ok` | The requested inspection or check succeeded, with no verified difference |
| 1 | `error` | Internal replay inconsistency |
| 2 | `invalid` | Invalid or unsupported request, bounds, source or save |
| 3 | `failed` | Replay difference, frozen expedition, failed building instruction or unbalanced stock |
| 5 | `incomplete` | Missing prefix, unresolved cue, unfinished mission or exhausted navigation budget |

Read `error.code` and the affected `field` when present. Compilation
failures may include a step or cue in `error.detail`. No report can prove
durability, delivery acknowledgements, recovery or requester identity
from these inputs. To verify the selected history of a closed copy or
approve a suffix, use [local project recovery](project-recovery.md).
`project capture` returns `unsupported_operation`.

## Local MCP

Configure the trusted host with arguments `["mcp","--projects"]`. The
default `mcp` catalog and its approval procedure are unchanged. The
project session is read-only and cannot be combined with write grants.

1. Follow [initialization](mcp.md#transport-and-results) and call
   `tools/list` with `{}`. Accumulate tools in order. Send each opaque
   `nextCursor` as `{"cursor":"…"}` to the next `tools/list` request
   until the field is absent. Discard the partial list on a repeat or
   invalid cursor. A stale cursor returns JSON-RPC `-32602`.
2. Call `taktvale_project_check` with `{"request":…}` or
   `taktvale_project_inspect` with `{"request":…,"boundary":6}`.
   The nested request is the CLI document. Resolve references against the
   tool's `inputSchema`. Check `structuredContent.status` even when the
   JSON-RPC request succeeded.
3. For a result longer than 16,384 bytes, use `taktvale_page` with
   `revision` and `offset` from the result. Read all fragments before
   another large result replaces them. Verify the final length and SHA-256.
   [Discovery cursors](https://modelcontextprotocol.io/specification/2025-11-25/server/utilities/pagination)
   and result offsets are independent.

With [trial_client](../action/examples/trial_client.rs) installed beside
the trusted executable, try the same two commands in either game.

```bash
trial_client tools/list --projects
printf '%s\n' '{"request":{"version":1,"game":"emberford","observed":{"sample":true}},"boundary":6}' |
  trial_client taktvale_project_inspect --projects
```

The client limits each frame and the accumulated compact catalog to 1 MiB,
discovery to 32 pages and assembled results to 4 MiB. Duplicate names,
repeated cursors, inconsistent offsets, digest mismatches and incomplete
frames fail the request. The server applies the CLI byte limit to the
compact inner request. On stdin the CLI counts whitespace as well.

## Measure discovery

```bash
cargo test --locked --release --manifest-path action/Cargo.toml --test cli \
  mcp::projects::measure_discovery_and_first_inspection -- --ignored --nocapture
```

The opt-in test starts fresh local sessions and alternates which catalog
runs first in six pairs per game. It counts request and response bytes
including LF after initialization. It lists the full catalog and inspects
Emberford boundary 6 or Alder Reach boundary 9. It checks the same native
view and history in both modes. Elapsed time includes local JSON, transport
and replay through the first result. It excludes process start and handshake.

On a Core i5-13500, two sets of six pairs per game and OS returned
the same view and trace across catalogs in every pair. The table shows
bytes per session and the median elapsed milliseconds of each set.
The same machine ran Windows x64 and Linux x64 under WSL 2. Each session
ran at reduced priority on two logical CPUs alongside other work. The
measurements cover this local client and these inputs only.

| Game | Catalog | Calls | Listing bytes | Total bytes | Windows ms | Linux ms |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Emberford | Standard | 2 | 254,005 | 271,200 | 56.8, 55.8 | 20.2, 19.9 |
| Emberford | Projects | 3 | 43,005 | 53,151 | 30.6, 30.5 | 10.0, 9.8 |
| Alder Reach | Standard | 2 | 254,005 | 276,161 | 51.4, 51.9 | 19.3, 21.0 |
| Alder Reach | Projects | 3 | 43,005 | 55,957 | 28.1, 28.2 | 9.6, 10.2 |

The standard catalog exposed 79 tools. The optional catalog exposed
two read-only operations and one result reader. The smaller scope
accounts for the reduction in listing bytes. Following the discovery
cursor costs one extra local round trip. Keep the standard catalog when
a workflow needs other tools.
