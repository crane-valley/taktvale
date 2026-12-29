# Prepare store depots

Generate build scripts and inspect their inputs offline. These commands
never run a store client, log in, upload files or change a live branch.
Use one [protected package](release-updates.md) per native target.
Keep the publisher's keys, plan, scripts, output cache and receipts
outside the install directory.

## Assign the files

Create a private JSON plan for the current game and target. Replace the
example IDs with the approved app and depot IDs. Each depot is a group
of files distributed together. The primary depot always carries the
native player, catalog and notices. List every group exactly once,
including any groups that belong in the primary depot.

```json
{
  "version": 1,
  "app": 100,
  "game": 41,
  "target": 3,
  "primary": 101,
  "depots": [
    {"id": 101, "groups": [1]},
    {"id": 102, "groups": [2, 3]}
  ]
}
```

A single depot can hold all groups. Split required data into separate
depots only when the distribution needs different file sets. Keep the
depot assignments stable between versions. Changing the player for
one platform does not require moving unchanged groups. Group IDs and
depot IDs occupy different namespaces.

Every listed depot must reach the same installation at the same time.
Configure the correct [platform, architecture and language rules](https://partner.steamgames.com/doc/store/application/depots)
and package access in the store. Avoid mounting two targets into the
same directory. These commands cannot check ownership, cross-platform
branch composition or remote mounting rules. Every group in a base
catalog is required. Do not use a conditionally delivered depot for one
of those groups.

To distribute optional data, [assign dedicated depots](optional-depots.md).
Use `isolate_base` to place the player and all required files under
`Taktvale/` and keep each optional directory outside that installation.
Existing plans map directly to the app root.

If the player carries a platform signature, add `code_signing` with
the absolute path to the [trusted signing settings](player-signing.md).
The verifier checks the current identity, including during renewal.
Signing runs only during package publication.

## Prepare and recheck

Build `taktvale-assets` with the `release` feature. Use the same
trusted profile and runtime key input as `audit-package`, including
[managed keysets](release-keys.md#package-and-run). Use absolute paths.
`RELEASE` is the **parent** of the published `Taktvale` directory.
Keep the installation, plan and profile immutable during verification
and any subsequent use. Allow one trusted writer to create new script
directories and the separate output cache.

```text
taktvale-assets prepare-depots PROFILE PLAN RELEASE preview
taktvale-assets check-depots PROFILE PLAN RELEASE preview
taktvale-assets prepare-depots PROFILE PLAN RELEASE candidate
taktvale-assets check-depots PROFILE PLAN RELEASE candidate
```

1. Prepare the preview. Check process success, `ok`, `full_verified`,
   the catalog digest, revision, app, game, primary depot and target
   IDs, file lists, per-depot totals, `uploaded: false` and `preview: true`.
   Require `code_signature_verified: true` for
   a signed player. Review the generated scripts under
   `depot-preview/`. Keep both receipts. The second command compares
   the directory against newly derived scripts, byte for byte.
2. In an authorized publishing environment, confirm the tooling's preview
   manifest matches the receipt. A local check does not build a remote
   manifest. Keep any login and service configuration separate.
3. Prepare the candidate only after reviewing file ownership and
   destination IDs. The new scripts under `depot-candidate/` turn off
   preview. Both candidate commands require an exact matching local
   preview for the same catalog, app and file assignments. The only
   intended difference is the preview flag. Check the
   candidate again immediately before an authorized submission. Compare
   the same catalog and depots. Both modes report `uploaded: false`.
   Never submit the entire release parent. Rebuild changed inputs in a
   new directory. Script generation refuses to overwrite prior work.

To correct only a plan, copy the complete, unchanged `Taktvale` directory
into a fresh release parent. Preserve permissions. Start again with a
preview and keep the earlier scripts with their original receipts.
Never edit a generated mapping or reuse a candidate from the old plan.

## What the checks cover

The [app and depot build scripts](https://partner.steamgames.com/doc/sdk/uploading)
use relative paths. Open `app_build_APPID.vdf` from its generated
directory. Keep the per-depot scripts beside it. The content root points
at the **complete** new installation and the build cache points at its
private sibling `depot-output/`. Each nonrecursive mapping names one
authenticated file at the installation root. There is no wildcard,
install script, credential, automatic activation, absolute build path
or user-supplied description. Neither the changed-files-only patch nor
the publisher's reconstructed installation participates.

The checker repeats the [full inspection](release-keys.md#final-inspection),
including a full read of the groups, and rejects unlisted installation
entries, ambiguous groups, changed scripts and mismatched signing policy.
The publisher controls the plan and trusted profile. Inspect both
independently. Raw file totals cannot establish the download size,
the client's staging cost or whether the installed game will start.
Keep both builds and receipts for the
[delivery comparison](delivery-measurements.md).
