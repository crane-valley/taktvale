# Map an optional pack to its own depot

Start with [offline depot preparation](depot-builds.md) for the base
and an independently [published expansion or language](optional-content.md).
Use this opt-in layout when the game should remain playable with any
subset of the optional depots. It is for depots managed under one base
app ID. Separately managed apps require a different delivery plan.

## Allocate directories and depots

Include the optional assignments in the trusted base depot plan.

```json
{
  "version": 1,
  "game": 9,
  "target": 3,
  "app": 100,
  "primary": 101,
  "isolate_base": true,
  "depots": [{ "id": 101, "groups": [1] }],
  "optional": [
    { "kind": "expansion", "id": 5, "depot": 102 },
    { "kind": "language", "id": 5, "depot": 103 }
  ]
}
```

Use the project's real numeric assignments in the private plan.
Give each kind and ID pair one unique depot, separate from all required
depots. The plan can reserve routes before packs are available.
The local tool accepts up to 1,024 optional routes per plan. Check the
actual allocations on the target service separately.
Each optional installation goes to a single depot, including its own
notices, catalog and groups.

| Depot | Files relative to the app installation |
| ---: | --- |
| 101 | `Taktvale/` with the player and every required file |
| 102 | `expansion-00000005/` with just the expansion |
| 103 | `language-00000005/` with just the language data |

The default base layout still maps to the app root. To add independent
packs, set `isolate_base` to true **before** generating base scripts.
Adjust the store launch path and working directory to the player under
`Taktvale`. Test the migration and cleanup of the previous layout before
releasing it. The [delivery checker](delivery-measurements.md) rejects
comparisons that change this layout.

## Generate a preview and candidate

1. Generate and check both [base script sets](depot-builds.md#prepare-and-recheck).
   Use the base keys for those checks. Keep the approved scripts,
   installation and inputs immutable.
2. Prepare one pack at a time. `BASE_RELEASE` is the parent of `Taktvale`.
   `RELEASE` is a separate directory containing the named pack. Use
   absolute local paths. Supply the pack's runtime content key through
   the private pipe for encrypted packs. A signed pack needs no key.
   With `with-keyset`, use the pack's authority, runtime envelope and
   runtime wrapping key.

```text
taktvale-assets prepare-addon-depot BASE_PROFILE LAYOUT BASE_RELEASE PROFILE KIND ID RELEASE preview
taktvale-assets check-addon-depot BASE_PROFILE LAYOUT BASE_RELEASE PROFILE KIND ID RELEASE preview
taktvale-assets prepare-addon-depot BASE_PROFILE LAYOUT BASE_RELEASE PROFILE KIND ID RELEASE candidate
taktvale-assets check-addon-depot BASE_PROFILE LAYOUT BASE_RELEASE PROFILE KIND ID RELEASE candidate
```

3. Read the report and compare the trusted app, base and pack catalog
   digests, layout digests, revisions, directory, depot, file list and
   bytes. Inspect the generated scripts under the pack's `depot-preview`
   and `depot-candidate`. The app script refers only to that pack's
   depot. It omits all other content and contains no activation rule.
   Preserve the base and other required manifests when composing a
   release. Never treat a single optional depot as a complete game build.
4. Recheck immediately before any separately authorized store operation.
   A different base or pack catalog needs a fresh preview and candidate,
   even when the pack is compatible with both base revisions. Changing
   a route also requires fresh base and pack scripts, including for
   previously approved packs. Adding a reservation early avoids having
   to revise the layout when the pack becomes available. Copy just
   the verified installation to a fresh private release directory to
   regenerate scripts.

## Scope

Each check revalidates the exact base scripts, base metadata and
configured platform signature. It verifies and audits every pack file
and compares the literal [file mappings](https://partner.steamgames.com/doc/sdk/uploading)
with the expected scripts. Each non-root destination ends in a slash.
Confirm the actual directory and filename for every file in the
service preview before approval.

For isolated builds, the app description and `layout_blake3_256`
bind the base catalog and **all** depot assignments, including unmounted
reservations. Hash these UTF-8 lines with BLAKE3, using single spaces
and an LF after every line.

1. `TVSET001 isolated APP BASE_PIN` with the decimal app ID and
   lowercase hexadecimal base catalog digest.
2. `file DEPOT NAME` for each required file, ordered by ascending
   numeric depot ID and then by bytewise filename.
3. `route DIRECTORY DEPOT` for each optional directory in bytewise
   directory order. Use decimal depot IDs throughout.

The add-on description uses the BLAKE3 digest of
`TVADD001 BASE_LAYOUT PACK_PIN` with one space between fields and
no newline. Supply the above layout digest and the pack catalog
digest in lowercase hexadecimal. Check that the pack receipt's
`base_layout_blake3_256` matches the approved base receipt. Reordering
the same routes has no effect. A different assignment fails the
comparison against existing scripts.
The scripts contain no keys. The base groups still require their own
`check-depots` run with the base runtime key.

The checks are local. Separately confirm the
[depot rules](https://partner.steamgames.com/doc/store/application/depots),
[expansion association](https://partner.steamgames.com/doc/store/application/dlc),
language selection, packages, branch composition and launch settings.
The tool cannot confirm entitlement, installation on a client, transfer
size or live behavior. Test the base alone, each pack separately and
the supported combinations. Include language changes, removal, missing
data and rollback while preserving affected saves.

For an update of just one pack, retain both candidates and the same
base release. [Check the delivery record](optional-delivery.md)
including the unchanged base manifests and the selected depot.
