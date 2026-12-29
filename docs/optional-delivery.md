# Check a single optional download

Use this check for an in-place update of one installed
[expansion or language pack](optional-depots.md). Keep the approved
base unchanged. For a base-only trial without optional mounts use
[the base procedure](delivery-measurements.md).

## Collect the evidence

1. Start with just the required base depots and the one selected
   optional depot installed. Exclude changes to the base, entitlement,
   language selection, other packs and sources of local transfers.
   An initial install or an interrupted job needs a separate trial.
2. Keep a single approved base profile, layout and complete release.
   Verify it separately using `check-depots` in candidate mode. Keep
   the preview and candidate scripts for both compatible pack releases
   under the same layout. The two pack policies must differ only in
   revision. Increase it for the second pack. Omit any mod publisher
   and keep the same content key for encrypted packs. Keep the three
   release directories separate. None may contain another.
3. [Capture an isolated client job](delivery-measurements.md#capture-an-isolated-client-job).
   Retain both build IDs and publisher records. Verify the base and
   selected pack on the client before and after the job. Resume the
   save and exercise the updated content. Confirm against independent
   records that only the selected depot changed. Keep raw evidence private.
4. Write one UTF-8 JSON object up to 1 MiB. The nested `delivery` is a
   [version 1 record](delivery-measurements.md#check-one-record-offline).
   Record **pack** revisions and pack catalog digests. Include all
   required base mounts and the selected optional mount in each
   snapshot, using canonical nonzero decimal strings for manifest IDs.
   The directory comes from the approved pack identity. Keep the base
   catalog and layout digests from the approved base receipt. This
   example uses invented counters and placeholders for the four
   lowercase hexadecimal digests.

```json
{
  "version": 1,
  "directory": "expansion-00000005",
  "base_catalog_blake3_256": "<fixed base digest>",
  "base_layout_blake3_256": "<fixed layout digest>",
  "delivery": {
    "version": 1, "origin": "fixture", "app": 100,
    "before": {
      "revision": 7, "build": 501,
      "catalog_blake3_256": "<earlier pack digest>",
      "depots": [{"id": 101, "manifest": "601"}, {"id": 102, "manifest": "602"}]
    },
    "after": {
      "revision": 8, "build": 502,
      "catalog_blake3_256": "<later pack digest>",
      "depots": [{"id": 101, "manifest": "601"}, {"id": 102, "manifest": "603"}]
    },
    "state": "complete", "isolated_remote_update": true,
    "download_bytes": 1234, "expected_download_bytes": 1234, "elapsed_ms": 2345
  }
}
```

## Check the record offline

Build `taktvale-assets` with `release`. Use absolute paths. Each release
argument names the parent of the respective installed folder.

```text
taktvale-assets check-addon-delivery BASE_PROFILE LAYOUT BASE_RELEASE KIND ID OLD_PROFILE OLD_RELEASE NEW_PROFILE NEW_RELEASE RECORD
```

For the direct command, supply the 32-byte pack **content key** once
on standard input for encrypted packs. A signed-only pack uses an empty
pipe. For [managed access](release-keys.md#package-and-run), prefix the
subcommand with `with-keyset AUTHORITY RUNTIME_ENVELOPE`. Use the pack's
`runtime.tvkey` and supply only the 32-byte runtime **wrapping key**
on standard input. Both profiles must be authorized by that generation,
including its minimum revision. Close the pipe in either mode. Keep
base keys and signing seeds out of this command.

Require process success and `ok`. The checker verifies the base catalog,
inventory, notices, player and configured code signature. It checks
all three previews and candidates, audits both pack installations and
requires an exact match between the selected depot and the changed
manifest. As with `check-addon-depot`, `full_verified` covers the pack
data. Check `base_revision` against the approved base. Require
`base_code_signature_verified` when platform signing is configured.
The base groups need their own audit (`base_groups_verified` is false).

`local_update` counts new and replaced pack files only.
`observation.delivery` preserves the supplied origin and counters.
Use `fixture` for rehearsals and `client` only for independent client
evidence satisfying the procedure. No service is contacted and
`remote_verified` is always false. Validation establishes consistency
with the local releases. It cannot establish actual delivery, the
source of counters, entitlement or a successful play session.
