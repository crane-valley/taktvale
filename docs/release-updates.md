# Package and update a player

Use this opt-in path for a self-contained native Rust player that reads
protected groups. It builds the player, verifies all selected data and
produces a complete installation. Given a verified older installation,
it also produces a directory containing only the files needed for an
update and tests reconstruction before publishing.

To distribute data separately, [package an expansion or language](optional-content.md)
beside the base installation. Each has its own revision and verified update.

[Release policy and keys](release-protection.md) · [Pack lists](../formats/pack/README.md#build-a-release) · [Runtime API](../formats/pack/src/release/catalog.rs) · [Integration test](../tools/assets/tests/release/package.rs)

## Choose group boundaries

For a globally numbered inventory, [plan groups automatically](asset-grouping.md)
using the dependency graph, edit history and a sealed byte budget. Pass the
resulting private directory as the `groups` field. To assign groups manually,
use the array below.

Assign stable, nonzero 32-bit IDs to 1–1,024 groups. Put products that
change together in one group. Separate large, stable content from
frequent edits. Use the existing pack list format for each group. Product
IDs are local to a group. Every dependency must resolve within that list.
Choose the same cook target for all groups.

A change to the product set, kind, version, length, BLAKE3 digest,
replacement permission or dependency edges rebuilds that group.
Reordering rows or dependency IDs alone preserves it. The comparison
uses the authenticated directory. An unchanged group needs no object
reads from the cook store. Keep the source objects for clean builds.
Never reuse a retired ID for an unrelated product or group.

## Publish

Use a trusted checkout, Cargo toolchain, game and private staging parent
on local storage. Run one writer and keep inputs immutable during the run.
Use absolute paths. Prepare a [trusted release profile](release-protection.md#set-the-game-policy)
for this game, target and revision. Choose a distinct target for each
platform. Allocate one published catalog per revision. Do not derive
trust or select the current revision from an unverified download.

Choose how the player learns the revision. A trusted launcher can supply
the approved revision at startup, allowing the same executable to load
the next catalog. If you compile the revision into the player, update it
in the game before every build and expect a player update each time.
The packager does not inject the revision into the build.

Optionally choose a [protection preset](release-presets.md) and run
`release-settings PROFILE PLAN` without key input. Compare the resolved
settings with the intended protection, mod authority and player options.

The plan selects a Cargo package, binary, approved notices and the
exact cook lists to publish. The notices must contain non-whitespace
UTF-8 text and fit in 16 MiB. The publisher checks every list and
dependency graph before invoking Cargo and rejects a changed list
afterward. For example, a Linux plan could use

```json
{
  "version": 1,
  "game": 41,
  "manifest": "/build/game/Cargo.toml",
  "bin": "player",
  "notices": "/build/legal/NOTICES.txt",
  "store": "/build/cooked",
  "groups": [
    {"id": 1, "list": "/build/lists/terrain.json"},
    {"id": 2, "list": "/build/lists/tables.json"}
  ]
}
```

Review the lists, player and notices before publication. The tool does
not infer licenses, validate game semantics or detect all private strings.
Use a locked binary on x86-64 Linux GNU or Windows MSVC. The optional
`features` array adds Cargo features to the defaults for both metadata
and compilation. Use up to 16 distinct names of 1–64 ASCII letters,
digits, underscores or hyphens, starting with a letter, digit or underscore.
For example, the [protected game rehearsal](protected-crossing.md)
selects `"bin": "taktvale-crossing-protected"` and
`"features": ["protected-player"]`. Review the selected binary and all
its features as trusted code.

For [independent page compression](pack-compression.md), compile the
player with the pack reader's `compression` feature and set
`"compression": "paged"` in the plan. Omit the field or use `"none"`
to require raw packs. The report lists actual paged group IDs in
`paged`, including reused groups. Enabling the option keeps unchanged
raw groups. Disabling it rebuilds previously paged groups for raw readers.

To [omit tracked caller details](release-protection.md#reduce-tracked-caller-information),
set `"omit_caller_locations": true`. Rehearse the resulting player and
review diagnostic changes before making it the next baseline.

To keep [private function maps](player-symbols.md), set `symbol_archive`
to a new absolute directory outside the release. Retain the returned
receipt separately from the map and the shipped files. Switching this
setting can change the Windows player and require a new signature.

Keep Cargo builds and the object store outside the stage. The
[release builder](release-protection.md#stage-a-native-player) remaps
paths, strips symbols, inspects the executable and runs Cargo with closed
stdin. The packager reads the publisher's keys only after the player build
finishes and never executes the resulting player. To
[sign and timestamp a PE player](player-signing.md) before finalizing
the catalog, set `code_signing` to the absolute path of trusted signing
settings. Check the separate `code_signature` receipt.

Use the [managed launcher](artifact-retention.md) with the following
arguments. On Linux, prefix `package` with `bash tools/check.sh`. On
Windows, prefix it with `artifacts.exe project ROOT CHECKOUT`. Give the
launcher the base signing seed and, for encrypted data, the content key
through a **private binary stdin pipe**, then close the pipe. Each value
is 32 bytes. Never supply a key in arguments, environment variables or
a plan. Keep build logs private.

```text
package --release PROFILE PLAN
package --release NEW_PROFILE PLAN --previous OLD_REVISION OLD_INSTALL
```

The launcher prints the retained parent directory on stderr. The first
command is a clean build. For the second, advance the revision and set
`OLD_INSTALL` to the previous `Taktvale` directory. The old policy must
match the new one except for the revision. On key rotation or a policy
change, make a clean release. Never fall back automatically on failed
verification.

For encrypted releases, follow [issue and retire release keys](release-keys.md)
to use separate vault wrapping keys for publishing and launching.
Use the direct tool with `with-keyset` for that path. The managed build
launcher above still takes raw key material.

To control the destination directly, build `taktvale-assets` with
`--features release`. Run `release-help` for JSON. The equivalent
`package-release` commands use the same stdin. For verification or
application, pipe **only** the content key if encrypted. Signed plaintext
needs no key for those two commands.

```text
taktvale-assets package-release PROFILE PLAN NEW_DIRECTORY
taktvale-assets package-release NEW_PROFILE PLAN --previous OLD_REVISION OLD_INSTALL NEW_DIRECTORY
taktvale-assets check-package PROFILE INSTALL
taktvale-assets audit-package PROFILE INSTALL
taktvale-assets apply-update NEW_PROFILE OLD_REVISION OLD_INSTALL UPDATE NEW_DIRECTORY [--max-install-bytes N]
```

Publication also inspects the native player, notices and authenticated
plaintext. Use `audit-package` with the same input as `check-package` to
repeat the [final inspection](release-keys.md#final-inspection).
Require exit success and JSON `ok` and `full_verified` before using the
output. Check `sealed` and `reused` for group IDs. The optional `update`
record gives the previous revision, files to transfer, their total bytes,
unchanged bytes, removed group IDs and the result of rebuilding an
installation. Preserve the trusted profile and receipts outside the depot.

`full_verified` covers the installation files. It cannot check the policy
inside the player or how a launcher passes it. Before publishing, start
the full installation and the restored update with the intended trusted
revision and load representative content. Check both against the expected
game state.

## Deliver and restore

* **Full installation.** Publish only the contents of `Taktvale/`.
  It contains `player` or `player.exe`, `NOTICES.txt`, `catalog.tvset`
  and one `group-XXXXXXXX.tvseal` per group with a lowercase hexadecimal
  ID. Keep profiles, plans, keys, build trees and test output outside.
  The catalog binds the executable digest. Changing the executable
  afterward, including adding a platform signature, invalidates it.
  Configure signing during publication. Supply any additional runtime
  libraries separately. The existing sample packagers keep their behavior.
* **Store updates.** [Generate and inspect depot mappings](depot-builds.md)
  for the complete new installation
  with stable paths. [SteamPipe](https://partner.steamgames.com/doc/sdk/uploading)
  can reuse matching chunks across builds. Avoid wrapping everything in
  a newly compressed archive. Steam handles delivery and installation.
* **File updates.** Send only `update/` to a client with the specified
  previous revision. It includes the new signed catalog. The installer
  derives the exact set of changed files from the two verified catalogs.
  It rejects missing, extra or substituted files. The catalog names
  the live groups. No deletion script or arbitrary path comes from a patch.
* **Activation.** Run `apply-update` in a trusted launcher. It verifies
  the old installation and writes a separate new one. It checks the exact
  inventory, executable, notices, signed headers and entire contents,
  including unchanged groups. Switch to `NEW_DIRECTORY/Taktvale` only
  after success and application checks. Keep saves and settings elsewhere.
  Failed updates leave the old files in place. A killed process can
  leave an incomplete stage. Discard it and retry with a fresh name.
  On Unix the tool syncs the directories as well as the files. On
  Windows it retries transient sharing errors during the final rename.
  Retain the old version across restarts and recheck before launch.
  On Unix the private staging directory is owner-only. Run the launcher
  and player as the same user. The verifier rejects an executable writable
  by the group or others. Shipped data files use mode 0644 and the
  player uses 0755 regardless of the publisher's umask. For a shared
  install, grant access through the platform installer after verification.
  Protect the revision selection and rollback policy in the delivery channel.

Allow space for a complete new installation. Pass `--max-install-bytes N`
to cap the staged file bytes, including carried files. The installer
deducts the length before copying each file. The default has no additional
cap. Account separately for filesystem allocation, the retained release
and the download. This limit neither reserves space nor predicts free disk
capacity.

Publishing an update also
writes the patch and a reconstructed `install test/Taktvale` tree.
The managed launcher reclaims the test copy only after comparing it
to the complete installation. Normal release files remain in place.
The publisher uses a temporary plaintext file for one changed group
at a time inside the private output directory, outside the install tree.
Use protected storage and restrict access to the staging parent. Do not
upload this parent or an interrupted build.

## Load a group

Use `taktvale-pack` with `protection`. The game needs no writer. Read
at most `MAX_CATALOG_BYTES + 1` bytes and reject excess data. With a
trusted current policy and a key supplied independently, a player can
read one group without opening unrelated groups.

```rust
use anyhow::{Context, Result};
use std::{fs::File, path::Path};
use taktvale_pack::release::{Catalog, Policy};

fn table(root: &Path, bytes: &[u8], policy: Policy, key: Option<&[u8; 32]>) -> Result<Vec<u8>> {
    let catalog = Catalog::open(bytes, policy)?;
    let group = catalog.group(2).context("missing tables")?;
    let file = File::open(root.join(group.file_name()))?;
    let mut release = catalog.open_group(group.id(), file, key)?;
    let batch = release.load(&[19], 2 << 20)?;
    let (_, data) = batch.iter().find(|(p, _)| (p.id, p.kind, p.version) == (19, 4, 1))
        .context("wrong table schema")?;
    Ok(data.to_vec())
}
```

A partial read authenticates the selected seal, directory and requested
products. Check the full installation before activation. Validate product
semantics in the game. A modified executable can bypass its own checks.
Use a trusted launcher to verify the player before running it.

## Approve a mod

Follow the [data mod workflow](mod-publishing.md) to issue a kit,
assemble a submission, review its exact contents, approve that digest
and check an independently distributed overlay. These commands work
offline and leave the installation unchanged.

Keep overlays outside the installation. If the profile allows mods, use
`seal-group-mod PROFILE SOURCE INDEX_DIGEST INSTALL GROUP NEW_FILE`
with the separate mod signing seed and, if needed, the content key.
Only a replaceable leaf with the same kind and version can be overridden.
Use `Release::mount_mod` with a physical size limit.

The mod parent for a standalone pack is its directory pin. For a group
it is the BLAKE3 digest of the entire signed 232-byte header. Obtain it
through `Release::mod_parent`. Also pin the current catalog revision.
An old mod needs approval for the new revision even when its group is
carried forward. Never use a group's original revision as the trusted
current revision.

## Catalog format

`TVSET001` uses unsigned little-endian integers. Its 128-byte prefix and
strictly increasing 44-byte rows form one Ed25519 message. The last
64 bytes are the publisher signature. The total length determines the
row count. The reader bounds the length and checks the signature and
expected policy before accepting any row.

| Offset | Bytes | Value |
| ---: | ---: | --- |
| 0 | 8 | `TVSET001` |
| 8 | 4 | Mode 1 signed or 2 encrypted, mod flag, two zero bytes |
| 12 | 4 | Target |
| 16 | 8 | Game |
| 24 | 8 | Current revision |
| 32 | 32 | Approved mod public key or zero |
| 64 | 32 | Player BLAKE3-256 |
| 96 | 32 | Notices BLAKE3-256 |
| 128 | 44 per row | Group ID (4), original seal revision (8), signed header BLAKE3-256 (32) |

The row commits to the complete [TVSEAL01 header](release-protection.md#tvseal01-format),
including the role, group ID, salt, directory pin and signature.
A group cannot be opened as a standalone base. A new seal uses fresh
randomness for encryption. Reuse means copying the original sealed bytes
unchanged. The public catalog reveals group IDs, update history and
file identities. The content key still has to reach the running game.

## Measure updates

Follow the [delivery measurement procedure](delivery-measurements.md)
to compare a completed client job with local file changes. Preserve
the exact plans, checked candidate directories and publisher records.

A synthetic player on Windows and Linux used three encrypted groups of 8 MiB,
2 MiB and 256 KiB. One byte changed in the smallest group. The player
and notices were unchanged. The test launcher supplied the expected
revision to the player at startup. The clean control sealed the same revised
inputs at a separate revision. On each OS, the reconstructed six files
matched the full installation byte for byte. Both players read the
10,747,904 payload bytes. These are file sizes before transport.

| Changed files relative to the first build | Bytes |
| --- | ---: |
| Fresh seals for all three groups and the catalog | 10,757,132 |
| One new group | 262,680 |
| New catalog | 324 |
| Complete file update | 263,004 |

A full rebuild is simpler for small releases. Fine-grained groups save
transfer bytes when changes are localized, at the cost of more files,
signatures and directory reads. One byte in a large encrypted group still
replaces that entire group. This measurement does not predict Steam
download size, store compression, patch time or local disk traffic.
Check real store builds before deciding where to split large products.
