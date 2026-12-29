# Ship an expansion or language separately

Use a **data-only** installation beside a [base release](release-updates.md)
for an expansion (including downloadable content) or a language pack.
A pack has its own signed catalog, notices, release profile, revision
counter and asset groups. It can be installed, replaced or removed without
rewriting the base or another pack. There is no second player.

For a store build, [map each optional pack](optional-depots.md) to a
separate depot under the same app and check both sets of scripts.

The game must support the selected assets, formats and languages. It
chooses the supported IDs, checks entitlement and controls activation.
A valid signature identifies published content. It does not grant a
purchase, select a language, authorize scripts or check save compatibility.
Keep the base playable when optional data is missing.

## Define a pack

Assign a stable, nonzero 32-bit number within each kind. For example,
`expansion` 5 uses `expansion-00000005` and `language` 5 uses
`language-00000005`. The suffix is eight lowercase hexadecimal digits.
Pass `ID` on the command line in decimal without a sign or leading zeros.
For example, `expansion 16` selects `expansion-00000010`.
Never put either directory under `Taktvale`. Its closed file list would
reject the extra entries.

Use a [trusted profile](release-protection.md) for each pack. Match the
base game and target. Select the pack's exact revision, publisher and
protection independently. Omit `mod_publisher`. The base mod authority
cannot issue packs. Use separate publishing and content keys for
independent access and rotation. This is a deployment recommendation.
If a publisher serves several catalogs, each signed group still identifies
its own kind and number. A pack commits to the base publisher
and a range of base revisions. Changing the base publisher requires a
new authorization.

The private plan accepts the same [manual group lists](release-updates.md#publish)
or [generated group directory](asset-grouping.md) as a player. Resolve
dependencies inside each group. Repeated group and product numbers in
different catalogs are independent. For paged content, first ensure
that the intended player supports [compressed pages](pack-compression.md).
Omitting `compression` selects `none`.

```json
{
  "version": 1,
  "game": 9,
  "kind": "language",
  "id": 5,
  "minimum_base_revision": 30,
  "maximum_base_revision": 32,
  "store": "<absolute object store>",
  "notices": "<absolute UTF-8 notice file>",
  "compression": "paged",
  "groups": [
    { "id": 1, "list": "<absolute pack list>" }
  ]
}
```

The minimum must be at least 1 and no greater than the maximum.
The range includes both endpoints. Test each supported base and the
game's fallback behavior before approving that range. Do not reuse a
revision for different content under one identity.

## Publish, check and update

Use the release build of the asset tool with the `release` feature.
Pass absolute local paths. Freeze all inputs for each command. Only the
publisher may write the new output and its parent. Use a fresh directory
for every attempt. The commands read a trusted base profile and the
path of the base `Taktvale` installation.

```text
taktvale-assets package-addon BASE_PROFILE BASE_INSTALL PROFILE PLAN NEW_DIRECTORY
taktvale-assets check-addon BASE_PROFILE BASE_INSTALL PROFILE KIND ID INSTALL
taktvale-assets package-addon BASE_PROFILE BASE_INSTALL NEXT_PROFILE PLAN --previous REVISION INSTALL NEW_DIRECTORY
taktvale-assets apply-addon-update BASE_PROFILE BASE_INSTALL NEXT_PROFILE KIND ID REVISION INSTALL UPDATE NEW_DIRECTORY [--max-install-bytes N]
```

- For `package-addon`, supply the add-on signing seed and then its
  content key if encrypted. For checking and applying, supply only
  the add-on content key if encrypted. Use the private binary pipe and
  close it. Each required field is 32 bytes. Never include secrets in
  plans, arguments, output or logs.
- For [managed keys](release-keys.md), prefix the subcommand with
  `with-keyset AUTHORITY ENVELOPE` for the **add-on** and use only its
  wrapping key. Publishing takes the publisher envelope. Checking and
  applying take the runtime envelope.
- The base check authenticates its catalog, file list, notices and
  player digest. It needs no base secret. `base_groups_verified` is
  false. Separately `audit-package` the base with its own keys and
  verify any platform signing policy before distribution.
- `NEW_DIRECTORY` receives the named installation. Pass that child as
  `INSTALL`, with the pack's own previous revision as `REVISION`.
  For a delta, both catalogs must authorize the chosen base, kind
  and ID. Use a complete installation when changing publishers, keys,
  protection or moving between incompatible base ranges.
- The publisher verifies the previous installation, carries unchanged
  groups forward, writes the changed files to `update` and rehearses
  reconstruction in `install test`. Pass only the `update` directory as
  `UPDATE`. Check the reported file list, bytes, reused and removed IDs.
- All three commands verify the complete add-on (`full_verified`) and
  audit its notices and plaintext products with the available keys.
  Budget a further full scan for this audit, including on check and
  update. Reserve partial reads for runtime access.
- The byte limit applies to the complete reconstructed pack. Allow
  additional disk space for old versions and staging. Keep the old
  trusted profile and installation until the new version passes checks.
  A failed command discards its new output when possible. After an
  interruption, never activate partial output. Retry into a fresh location.
  To roll back, verify and select the retained version if still authorized.

## Load and activate

Verify the [base catalog](release-updates.md#load-a-group). Take the
selected `AddonId` and `Policy` from a trusted game configuration.
Read the add-on's `catalog.tvset` within `MAX_CATALOG_BYTES` and call
`AddonCatalog::open(bytes, &base, policy, id)`. Check the notice digest.
Use `open_group` on this catalog with the add-on key. The same
authenticated window and batch reads are available. Verify all files
before activation or use `check-addon` at installation time and keep
the installation immutable.

Keep saves and caches scoped by the pack identity, catalog digest and
revision. A missing, unauthorized or corrupt optional group must not
resolve to a base product with the same local ID. Stop using the pack
before removing it. Preserve affected saves and offer a compatible
version or an explicit fallback. The fixed base launch protocol does
not forward add-on credentials.

## Catalog format

`TVADD001` uses the [base catalog](release-updates.md#catalog-format)
length limits, little-endian integers, strictly ordered group rows and
a final 64-byte Ed25519 signature over the prefix and rows. The first
128 bytes have a separate interpretation. The reader verifies the signature
with the trusted add-on publisher's public key. Only groups selected by this catalog are valid.

| Offset | Bytes | Value |
| ---: | ---: | --- |
| 0 | 8 | `TVADD001` |
| 8 | 1 | Mode 1 signed or 2 encrypted |
| 9 | 1 | Kind 1 expansion or 2 language |
| 10 | 2 | Zero |
| 12 | 4 | Target |
| 16 | 8 | Game |
| 24 | 8 | Add-on revision |
| 32 | 4 | Add-on number |
| 36 | 4 | Zero |
| 40 | 8 | Minimum base revision |
| 48 | 8 | Maximum base revision |
| 56 | 8 | Zero |
| 64 | 32 | Base publisher public key |
| 96 | 32 | Notices BLAKE3-256 |

Publish each asset group with `Publisher::seal_addon_group` and use
`sign_addon` for the catalog. [Role 3](release-protection.md#tvseal01-format)
includes the pack kind, pack number and group ID in the signed header.
The writer rejects a group from the base or another pack even when
the game, publisher, target and local IDs otherwise match. Each new
encrypted seal also uses fresh random salt. Reuse copies a previously
verified seal unchanged.

The visible catalog exposes the pack identity, supported range, base
publisher, group IDs and their original seal revisions. It contains
no install paths, executable, entitlement records or product text.
See the [reader tests](../formats/pack/src/release/tests.rs) and
[tool rehearsal](../tools/assets/tests/release/addons.rs).
