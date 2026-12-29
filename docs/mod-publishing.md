# Create, review and distribute a data mod

A mod for a [packaged game](release-updates.md) can replace selected
cooked data in **one** catalog group. A separate publisher approves
the exact replacements. The player can mount the result without
editing its installation. All commands below run locally. Use the
release tool built with `release`, absolute local paths, an immutable
copy of each input and a fresh destination for each output.

## Prepare the game

1. Give a trusted [release profile](release-protection.md#set-the-game-policy)
   a distinct `mod_publisher`. Keep the base signing seed separate.
   A [preset](release-presets.md) ending in `_mods` requires this profile.
2. Set `replaceable` on each eligible leaf at cook time. Choose only
   data the game can validate and safely replace. A leaf has no
   dependencies. Do not enable replacements for code, scripts, paths,
   authority data or inputs that select executable content.
3. Publish the base and verify the installation. Give the trusted mod
   publisher and reviewers an authenticated profile and installation.
   For encrypted groups, give those operators access to the runtime
   content key through the [private pipe](#key-input). Creators need
   only the kit and format instructions.
   The current launcher with a fixed key message does not carry a mod
   authority. Use a game that explicitly supports mounting overlays.
4. Export one kit for a permitted group in the current revision.

```text
taktvale-assets make-mod-kit PROFILE INSTALL GROUP NEW_FILE
```

The kit contains game, target, revision and group IDs, catalog and base
commitments, protection mode, byte limit and eligible product IDs with
their kinds and versions. It omits payloads, signing keys and paths.
The kit and request are each limited to 1 MiB. A group supports up
to 4,096 products. The sealed file has its own 64 MiB budget.
Publish the kit and provide its `kit_blake3_256` through a trusted
channel. Document the game-specific data formats and validation rules
for creators. Do not give creators the installation's content key.

## Create a submission

Use an empty input directory. Place the cooked replacements for a
nonempty subset of the kit there. For each product use `product-`,
exactly eight lowercase hexadecimal digits and `.bin`. Product 1 uses
`product-00000001.bin`. A file must have the format and version
specified in the kit. There are no subdirectories or extra files.

```text
taktvale-assets make-mod KIT KIT_DIGEST INPUT_DIRECTORY NEW_DIRECTORY
```

No keys are required. The tool verifies the kit digest and checks
the names, nonempty data, size budget, build paths and release markers. It copies
only the replacements and creates a canonical `request.json`. Give this
directory to the reviewer. It contains plaintext, even for encrypted
games. Keep private inputs and working files separate. A replacement
can occupy less than the 64 MiB cap and still exceed the budget because
the limit includes the pack, signature and encryption overhead.

## Review and approve

Use an isolated review area. Treat every submission as untrusted.
Prefer a local copy with no links. Keep every submission outside the
game installation.

```text
taktvale-assets review-mod PROFILE INSTALL GROUP SUBMISSION
taktvale-assets approve-mod PROFILE INSTALL GROUP SUBMISSION REVIEW_DIGEST NEW_FILE
```

1. Review checks the installation, derives a fresh kit from the trusted
   catalog and compares the complete file set and exact request bytes
   with the submitted data. It scans the replacements for build paths,
   release markers and, when encrypted, the supplied content key.
   The report lists the replacement IDs, kinds,
   versions, byte counts, content hashes and expected sealed size.
2. Check each payload against the reported hash. Validate schema,
   resource use, behavior, permissions and distribution rights with
   the game's own review process. Generic byte checks cannot establish
   these properties. Never run executable content from a submission.
3. Record `review_blake3_256` with the approval in a trusted ledger.
   Use the reviewed value from that ledger. A hash supplied by the
   creator alone cannot authorize publication.
4. Approval repeats the checks, requires the same review digest and
   also scans for the mod signing seed. It packs that snapshot without
   reopening the submitted files. Keep the output parent private and
   allow room for a temporary raw pack and a sealed file. The temporary
   file is unlinked on creation or removed on close. The tool signs
   with the mod publisher, mounts the staged result against the base and
   verifies the approved index before publishing a single new overlay.
   The submission and installed files stay unchanged.

The review digest commits to the exact request, including the kit
digest and sorted product identities. A new revision, changed catalog,
different group or different payload needs another review. Preserve
`catalog_blake3_256`, `review_blake3_256` and `file_blake3_256` from
the approval result together with the kit and review records. If encrypted, a
second approval can produce different sealed bytes. Retain the exact
approved file for redistribution.

## Distribute and check

Distribute only the approved overlay. Keep it outside the installation.
Send its `file_blake3_256` in a trusted release record. After transfer
verify that pin and mount the overlay against the expected installation.

```text
taktvale-assets check-mod PROFILE INSTALL GROUP FILE FILE_DIGEST
```

The check loads one bounded snapshot, checks its digest, verifies the
catalog and mod signature and exercises the normal eligibility, byte
limit and integrity checks. A game should verify the digest of the
same snapshot it passes to `Release::mount_mod` with
the same limit, validate the loaded data and preserve both base and
overlay pins with replay or save metadata. Unmount to use the base.
To withdraw approval, stop offering the approved digest and move the
trusted game policy to a fresh revision. A group reused byte for byte
still requires new mod approval for that revision. Old trusted builds
can continue to accept old mods while allowed to run.

## Key input

Use a private binary pipe on standard input and close it after the
expected bytes. Keep all key material out of plans, arguments, logs,
submissions and distribution files.

| Command | Signed | Encrypted |
| --- | --- | --- |
| `make-mod` | none | none |
| `make-mod-kit`, `review-mod`, `check-mod` | none | 32-byte content key |
| `approve-mod` | 32-byte mod signing seed | mod signing seed followed by the 32-byte content key |

These commands use the separate mod workflow. The base signing seed
and managed launch envelope are never required. The lower-level
[seal-group-mod operation](release-updates.md#approve-a-mod) remains
available to trusted publishers managing their own review records.
