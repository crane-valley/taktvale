# Measure a delivered update

Use this procedure for one in-place update of one target on an isolated
test client. A local changed-file total, build preview, upload report
and client download counter measure different work. Keep the units in
bytes. The time to install includes staging and committing the files.

## Prepare the comparison

For a **base update**, keep both complete
[depot candidates](depot-builds.md), including the previews, profiles,
plans and check receipts. Choose increasing revisions of the same game,
target, protection and publisher. Keep the app, primary depot, base
directory layout, player signing identity, optional assignments and
mounted depots fixed. Mount only the required base depots. For signed
players both candidates must pass verification with the same certificate
selector. Test a change of signing keys or distribution separately.

For an **expansion or language update**, use the
[single-pack procedure](optional-delivery.md) to select a fixed base,
two pack candidates and the correct record format.

## Capture an isolated client job

Use these steps after selecting the candidates for either trial.

1. For a real trial use only already authorized test builds and an
   isolated branch. Confirm each build ID and its depot manifest IDs
   against the publisher's records. Match those records to the catalog
   digests in the receipts. Do not infer a build ID from a revision.
   A local candidate alone is insufficient for this step.
2. Start the client at the earlier build. Verify the complete install
   against the approved starting catalogs. Run the game and keep a
   save outside the installation. Confirm there are no incomplete jobs, additional
   downloads, preloads or staged copies of the new build. Disable local
   transfers and shared content caches for this trial. The old
   installation must stay in place.
3. Record the app, installed build and all mounted depot manifests.
   Consult the [client diagnostics](https://partner.steamgames.com/doc/sdk/uploading)
   including `app_status`, the application's install state file and
   the content log. Keep raw evidence private. Do not copy client logs,
   account details, credentials, machine names or paths into a report.
4. Allow just the update to the selected second build. Time the interval
   from starting the job to the client's completed installation state
   with a monotonic clock. Stop before launching the game. Record
   the job's exact final downloaded bytes and expected
   download bytes from the same run. Exclude installation size, local
   reuse and disk activity. Reject rounded displays, missing counters,
   other sources, retries, interruptions and concurrent jobs. If the
   client cannot report exact counts, leave the trial unmeasured.
5. Recheck the installed build, all manifests and the expected catalogs.
   Audit the installed files, launch and resume the save. Record only
   successful trials. For repeats, restore the same starting state,
   including cache conditions. Report trials separately and retain
   the evidence privately for review.

## Check one record offline

Write a strict JSON object. The example has deliberately synthetic
counters and placeholder digests. Use exact lowercase catalog digests
from the two candidate receipts. Manifest IDs are nonzero unsigned
64-bit integers encoded as canonical decimal strings. Keep the ID of
an unchanged depot. A depot whose mapped files changed must have a
different manifest ID. For this controlled comparison, exclude a
trial if even a byte-identical depot with the same file list received
a new manifest ID. Investigate it separately with the publisher.

Use distinct nonzero JSON integers for the two build IDs. Both byte
counters must be positive and equal. Record a positive duration in
milliseconds. All five numbers must fit in unsigned 64 bits. Preserve
integer precision when exporting the record. Each snapshot must list
all expected depots once. A manifest belongs to only one depot.

```json
{
  "version": 1,
  "origin": "fixture",
  "app": 100,
  "before": {
    "revision": 1, "build": 501,
    "catalog_blake3_256": "<earlier digest>",
    "depots": [{"id": 101, "manifest": "601"}, {"id": 102, "manifest": "602"}]
  },
  "after": {
    "revision": 2, "build": 502,
    "catalog_blake3_256": "<later digest>",
    "depots": [{"id": 101, "manifest": "603"}, {"id": 102, "manifest": "604"}]
  },
  "state": "complete",
  "isolated_remote_update": true,
  "download_bytes": 1234,
  "expected_download_bytes": 1234,
  "elapsed_ms": 2345
}
```

Use `origin: "fixture"` for a rehearsal. Use `"client"` only for a
real observation that meets **all** the conditions above. The
`isolated_remote_update` field declares those conditions for a client
record and simulates them for a fixture. Never change the origin of a
rehearsal to count it as an observation.

Build `taktvale-assets` with `release`. Use absolute paths and the
runtime pipe or [managed keyset](release-keys.md#package-and-run)
used by `check-depots`. Supply the key once. Both profiles must be
authorized. Each release argument names the parent of `Taktvale`.

```text
taktvale-assets check-delivery OLD_PROFILE OLD_PLAN OLD_RELEASE NEW_PROFILE NEW_PLAN NEW_RELEASE RECORD
```

Require process success and `ok`. The checker reopens both installations,
verifies their previews and candidates, audits all groups and checks
that the supplied record is consistent with the two catalogs and depot
layouts. It separates `local_update` (whole replacement files) from
`observation` (reported client job counters or fixture inputs). A file
removed from the new catalog has no replacement bytes. Reassignment
can change a depot manifest without changing a file's bytes.

The checker never contacts a service. It cannot authenticate a client
observation, publisher records, the cache state or a successful play
session. `remote_verified` is always false. Review the independent
evidence before quoting any measurement. A fixture exercises the
checker only. It gives no evidence about transfer size or timing.
