# Recover a local project and approve a write

Use the same development command to check what a closed [Emberford
expedition](emberford-recovery.md) or [Alder Reach settlement](settlement-storage.md)
retained. Compare it with an inline source before authorizing the remaining
inputs. Recovery reads the native selection without publishing, repairing
or resending anything.

## Try it on disposable stores

Build the [action binaries](action.md#run-and-inspect) and put them on
the path. Use a new private directory on a local disk. The native commands
own creation, import and export. The shared operations require an existing
store, including its original `writer.lock`.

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
match the preview target. Check `pending_repairs` on every selection.
The sample reaches input 36 and publication 37 because one receipt also
reached the settlement's local receiver. The equivalent expedition
commands use `river`, `river.json` and its own ID.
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
| `applied` | 0 | The writer published the suffix and reread the exact target while holding the lock. |
| `refused` | 4 | No publication was attempted. Check the reason, source, selected history and approval. |
| `partial` | 5 | A matching prefix lies inside the interval or one delivery follows its last input. Review the phase and preview the remaining work from its boundary. |
| `unavailable` | 5 | The store could not be locked or verified. Preserve it for inspection. No grant is issued. |
| `uncertain` | 5 | Stop. Treat the attempted interval as unresolved, even if the last native call may have succeeded. |

For errors before comparison, check `status` and `error.code`. A missing
source prefix gives `incomplete` and `error.detail.boundary` names the
first unavailable boundary. Invalid requests exit 2. Source compilation
uses the [same failure codes](project-operations.md) as inline inspection.
A denied write exits 4. A stale grant or a store outside the interval
cannot fast-forward, roll back or replay the proposal.

After `uncertain`, process loss or a missing reply, withhold any downstream
effects. Close the writer and preserve a copy of the entire directory.
Run `recover` there with the original document. Read `reason` and `attempt.stage`
(`publish` or `readback`). `completed_through` and `completed_ordinal`
record the initial position or the last native call that returned
successfully. `attempting_through` names the upper end of the attempted
step. Even a completed native call can be followed by a failed final
check. These counters alone cannot identify the selected bytes. Compare the fresh
selection before preparing a new request on the intended directory.
Never retry the batch automatically. `requester` stays `unknown` even
when all inputs match.

### What the positions prove

* **Emberford** publishes the verified suffix with one selector change.
  `boundary` and `ordinal` count expedition ticks. `tip` hashes the complete
  selected recording. The native details include mission, rules, stage,
  the two local clocks and optional anchor and decimal world ticks.
  Placement must match exactly. The tape retains three command bytes
  from each four-byte turn. `connection_mask` is `not_stored`. Neither
  connection history nor the submitter can be recovered from it.
* **Alder Reach** counts inputs separately from publication events. The
  plan must reproduce the stored image, ordinal and linked tip. A match
  needs the full projected history even after a checkpoint import.
  `trace` covers input replies and is null when that history cannot be
  established. `effects.statuses` lists native replies in suffix order.
  A conflict can consume an input. `applied` confirms the history, so
  inspect statuses before assuming an order succeeded.
* Each planned acknowledgement lists its input index, receipt key and
  `publish_delivery`. The writer requires the matching retained receipt
  and a valid acknowledgement. A local delivery can commit first. In
  the example, `delivered_pending_ack` at boundary 35 and ordinal 36 means
  the receiver already has the receipt. A request ending at 35 reports
  `partial` with the matching input trace. A fresh approval for input 35
  publishes only the acknowledgement. The receiver digest stays fixed
  as the ordinal advances to 37. A different continuation is refused.
  `effects.checkpoint_repairs` lists native checkpoint repairs queued
  after fallback. A change in that list invalidates an earlier approval.
  The top-level `pending_repairs` names files reconstructed on the read
  that produced `selected`, even for a refusal or an already selected
  target. Preserve a copy if this list is nonempty. Recovery never repairs
  the original. A later approved suffix can publish those repairs. If
  the writer's final check needs a fallback, it returns `uncertain`
  with `readback_needs_repair`. Inspect the selected history again.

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

The [controller](../action/host/src/project.rs) shares lock selection, interval
checks, approval, progress reporting and the final comparison. Separate
[expedition](../action/expedition/src/frontier/crew/store/project.rs) and
[settlement](../action/settlement/src/store/project.rs) adapters preserve the
native publication units, formats and recovery rules. Duplicating the
controller would leave two different permission and retry policies to
audit. A second journal would add a competing commit point. Projection
and rereading cost extra CPU and bounded memory on this offline path.
There is no new background process or runtime dependency.

The approval is SHA-256 over a compact JSON tuple of
`taktvale-project-write-1`, canonical local root, game, source revision,
`from`, selected position with pending repairs, target position and
effects. The host grants permission. The digest only identifies the
reviewed proposal. A write acquires the existing exclusive lock and
repeats the checks before the first publication. Recovery uses a [shared file lock](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock_shared).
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

The [fault tests](../action/tests/project.rs) interrupt the native
and shared calls at the same nine expedition and thirteen settlement
points. They compare the directory bytes and reopened selections. The
suite also terminates child writers before and after selection and
between delivery and acknowledgement. It injects a failed final read
after each writer has completed its native calls and exercises a fallback
when a new checkpoint cannot be read. A broken control repeats an
acknowledgement. Inventory stays the same but the extra input and changed
tip expose the duplicate. The [CLI and MCP tests](../action/tests/cli/mcp/store.rs)
cover lost stdout, consumed grants, missing prefixes, large replies,
world clocks and agreement with inline inspection.

### Move a closed copy between operating systems

The release comparison used Windows and Linux on one computer. Start
with the same samples as above. Approve the first interval, close the
writer and preview the second interval on the source. Copy the complete
directory to the other system. Check that the original approval for the
second interval is refused there. Review a fresh preview for the new
path, approve it and reopen the result. Repeat in the other direction.

| Sample | Input boundaries | Final ordinal | Files per copy | Bytes per copy |
| --- | --- | ---: | ---: | ---: |
| Emberford | 0 → 901 → 3,518 | 3,518 | 3 | 24,731 |
| Alder Reach | 0 → 35 → 64 | 93 | 98 | 66,482 |

For the control, use an independent new store for each game and call
`taktvale-party frontier advance DIR STOP` or
`taktvale-camp run DIR STOP --sample` at the same two stops. Both
directions matched the native file names and contents at the final
boundary. The four relocated copies rejected the old approvals. The
selections, projected effects and recovery results agreed across hosts.

The checks cover closed local stores and process interruption. Power
loss, live server failover, hostile filesystem races and external
delivery services require separate evidence.
