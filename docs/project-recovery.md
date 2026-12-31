# Recover a local project and approve a write

Use the same development command to check what a closed [Emberford
expedition](emberford-recovery.md) or [Alder Reach settlement](settlement-storage.md)
retained. Compare it with an inline source before authorizing the remaining
inputs. Recovery only reads. It writes, repairs and resends nothing.

## Try it on disposable stores

Build the [action binaries](action.md#run-and-inspect) and put them on
the path. Use a new private directory on a local disk. The native commands
create, import and export. The shared operations need an existing
[world](world-journal.md#the-file) with its `writer.lock`.

```bash
taktvale-party frontier create river
taktvale-camp create village --sample
taktvale project store-schema
echo '{"version":1,"game":"emberford","observed":{"sample":true},"from":0,"through":6}' > river.json
echo '{"version":1,"game":"alder-reach","observed":{"sample":true},"from":0,"through":36}' > village.json
taktvale --read-only project recover river < river.json
taktvale --read-only project recover village < village.json
```

Review `revision`, `selected`, `target` and `effects` for **one** store.
Only a `ready` result offers an `approval`. For example, to authorize the
village proposal, replace `ID` with its 64 lowercase hexadecimal digits.

```bash
taktvale project write village ID < village.json
taktvale --read-only project recover village < village.json
taktvale-camp inspect village
```

The write must report `applied` and the fresh read `selected`. Both must
match the preview target. The commands for the expedition use `river`,
`river.json` and its own ID.
Do not pipe a preview straight into a write.

## Request and results

Send UTF-8 JSON with exactly `version` (1), `game`, `observed`, `from` and
`through`. Use the [inline source forms](project-operations.md) and byte
limits. `project store-schema` returns the request schema and document
limit. Supply the full history from zero. Both bounds are absolute input
counts, at most 36,000 for Emberford and 2,048 for Alder Reach. The suffix
contains indices `from` up to but excluding `through`. The starting boundary
guards against applying only part of a proposal by accident.

The adapters validate the resolved source, including the entire tape of
a save. They project through the requested boundary and compare the
selected prefix from zero, including inputs before `from`. `work` describes
source coverage and the number of verified save inputs. A store can have
much less physical history than the inline document. Use the native tools
for longer or otherwise unsupported histories.

| Outcome | Exit | What to do |
| --- | --- | --- |
| `ready` | 0 | Inspect the matching start and projected suffix before authorizing it. |
| `selected` | 0 | The exact target is already selected. Stop. This includes a matching empty interval. |
| `applied` | 0 | The writer replaced the world and reread the exact target while holding the lock. |
| `refused` | 4 | Nothing was written. Check the reason, source, selected history and approval. |
| `partial` | 5 | The world matches and lies inside the interval. Preview the remaining work from its boundary. |
| `unavailable` | 5 | The store could not be locked or verified. Preserve it for inspection. No grant is issued. |
| `uncertain` | 5 | The write failed or its result could not be read. The world holds the old or the new history. |

For errors before comparison, check `status` and `error.code`. A missing
source prefix gives `incomplete` and `error.detail.boundary` names the
first unavailable boundary. Invalid requests exit 2. Source compilation
uses the [same failure codes](project-operations.md) as inline inspection.
A denied write exits 4. A stale grant or a store outside the interval
cannot fast-forward, roll back or replay the proposal.

After `uncertain`, process loss or a missing reply, withhold any downstream
effects. A write replaces the whole world file, so no part of an interval can be
saved alone. Run `recover` with the original document. `selected` means that the
write landed, `ready` that it did not. Compare the selection before preparing a
new request. Never retry the batch automatically. `requester` stays `unknown`
even when all inputs match.

### What the positions prove

* The stored start and every stored event must begin the proposal. `tip` proves
  both. Another map or mission gives `start_mismatch`, another input
  `history_mismatch`.
* **Emberford** counts turns. The native details include mission, rules, stage,
  the two local clocks and optional anchor and decimal world ticks. Placement
  must match exactly. Neither the connections nor the submitter of a turn can be
  recovered.
* **Alder Reach** counts inputs. `effects.statuses` lists the replies in suffix
  order. A conflict can consume an input. `applied` confirms the history, so
  inspect statuses before assuming an order succeeded.
  `effects.acknowledgements` lists the index and receipt key of each
  acknowledgement. A key that no waiting receipt has refuses the whole proposal
  with `invalid_acknowledgement`.
* A village with a [campaign exchange](settlement-storage.md#return-from-a-campaign)
  has no `trace` and cannot match a plan.

## Local MCP

The trusted host starts `taktvale mcp --project-store DIR`. Follow
[tool discovery and result paging](project-operations.md#local-mcp) for
`taktvale_page`, `taktvale_project_recover` and `taktvale_project_write`.
Both project tools take `{"request":…}` with the CLI document inside.
Neither accepts paths, flags or an approval from the client. The default
catalog and `mcp --projects` keep their existing permissions.

The host can relaunch with `--project-store DIR --allow-project-write ID`
after reviewing the preview. The first write dispatched to the project
handler consumes the grant, including an invalid document, mismatched
proposal or lock failure. A malformed RPC or tool envelope rejected before
dispatch cannot execute a write. Notifications never execute tools.
Requests run serially. Read the complete result before another large
call replaces it. The [tool annotations](https://modelcontextprotocol.io/specification/2025-11-25/server/tools)
help discovery. Authorization is enforced again inside the handler.

With [trial_client](../action/examples/trial_client.rs) beside the
executable, read the expedition proposal with the same host-selected root.

```bash
trial_client tools/list --project-store river
printf '{"request":%s}\n' "$(cat river.json)" |
  trial_client taktvale_project_recover --project-store river
```

## Why share only admission and recovery

The [controller](../action/host/src/project.rs) selects the lock and checks
the interval, the approval and the result over the shared
[journal](world-journal.md). The [expedition](../action/expedition/src/host/project.rs)
and [settlement](../action/settlement/src/host/project.rs) adapters turn a
source into a journal and describe its position and effects. Projection and
rereading cost extra CPU and bounded memory on this offline path.

The approval is SHA-256 over a compact JSON tuple of
`taktvale-project-write-2`, canonical local root, game, source revision,
`from`, selected position, target position and effects. The host grants permission. The digest only identifies the
reviewed proposal. A write acquires the existing exclusive lock and
repeats the checks before it writes. Recovery uses a [shared file lock](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock_shared).
Require a trusted directory tree, stable ancestors and cooperating
writers. Keep host configuration out of the client's control. Approvals
are specific to the path and selection. Restarting with the same flag
can rearm a grant if the original selection is restored at the same path.
Remove write flags after use. This protocol does not promise durable
request deduplication across restored backups.

## Repeat the comparison

```bash
cargo test --locked --manifest-path action/Cargo.toml --test project
cargo test --locked --manifest-path action/Cargo.toml --test cli mcp::projects
```

The [fault tests](../action/tests/project.rs) stop a write of either game before,
between and after its steps and compare the reopened selection. The suite also
kills child writers before and after the file is replaced and fails the final
read. A repeated acknowledgement shows up as another tip. The
[CLI and MCP tests](../action/tests/cli/mcp/store.rs) cover lost stdout, consumed
grants, missing prefixes, large replies, world clocks and agreement with inline
inspection.

### Move a closed copy between operating systems

Approve the first interval, close the writer and preview the second one. Copy the
directory to the other system or use `export` and `import`. The approval from the
first computer is refused there, because it names the path. Review a fresh
preview, approve it and reopen the result. The export of the same history has the
same bytes on Windows and Linux.

The checks cover closed local stores and process interruption. Power
loss, live server failover, hostile filesystem races and external
delivery services require separate evidence.
