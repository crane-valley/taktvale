# Protect a game's release

[Reader](../formats/pack/src/release.rs) · [Offline publisher](../formats/pack/src/release/publish.rs) · [Asset CLI](../tools/assets/src/release.rs) · [External game fixture](../tests/consumer/src/models.rs)

Choose the reader in trusted game code. Keep editable projects, source
associations and debug builds separate from the files sent to players.
These options apply to [cooked packs](../formats/pack/README.md). Existing
games and their loose files keep their current behavior.
To ship a complete player and reuse protected groups, follow
[Package and update a player](release-updates.md).

| Game's choice | Trusted input | What a player can read |
| --- | --- | --- |
| Plain `Pack` | Target and independently pinned index digest | Unencrypted data. The game can allow explicitly pinned leaf replacements. |
| `Release` with `Signed` | Policy and publisher public key | Unencrypted data committed by the signed directory pin. |
| `Release` with `Encrypted` | Same, plus a separately delivered random content key | Data decrypted and authenticated on demand, including the directory. |

Both protected modes reject a raw pack, a different mode, game, target or
revision, and a missing or invalid signature. Never retry a failed open
with a weaker reader. Use separate policies for products with different
trust requirements. A file that supplies its own verification key cannot
establish the publisher's identity.

## Set the game policy

Enable `protection` on the `taktvale-pack` dependency of the shipping
game. Pin a `Policy` in the trusted build or obtain it from an
independently authenticated update channel. Do not load settings from an
editable file beside a download. The CLI uses a private, strict JSON
description of the same settings. This example uses placeholders.

```json
{
  "version": 1,
  "game": 41,
  "target": 3,
  "revision": 18,
  "protection": "encrypted",
  "publisher": "<64 lowercase hex digits from release-public>"
}
```

* Assign a stable nonzero 64-bit game ID and a nonzero 32-bit cook target.
  Choose `signed` or `encrypted`. Use one standalone base or one release catalog per nonzero 64-bit
  revision within that game and target. Allocate a new revision for
  changed data or permissions. The player checks equality. Control which
  builds may run and any rollback through the delivery channel.
* Omit `mod_publisher` to disable replacements. To approve data mods, add
  that field with a **different** Ed25519 public key in the same encoding.
  Set `replaceable` only on permitted leaf IDs when cooking the base.
  Both checks apply. Changing the mod authority requires a new signed base.
  Use the [mod tools](mod-publishing.md) to share eligible IDs, review
  replacements and distribute an approved overlay.
* Keep separate random 32-byte Ed25519 seeds for the two signing roles.
  Keep them on the publisher. For encryption, provision a third random
  32-byte content key. Obtain key material from a secure provider.
  Give the player only the necessary public keys and access to the
  content key. Never ship a signing seed. Rotate the trusted policy,
  pack and required key together. Revoke old trust through an update.
  See [issue and retire release keys](release-keys.md) for separate
  publisher and runtime envelopes, operator-controlled rotation and
  final inspection.
* A content key available to a running game can be recovered. Treat
  encryption as a barrier to casual inspection of stored data. An
  unmodified reader still checks publisher authorization independently
  of that key. This cannot prevent copying visible content, inspecting
  process memory or replacing a player.

For packaging, [preview a named preset](release-presets.md) against
this policy before granting the build process access to any keys.

## Stage from a trusted build

Build `taktvale-assets` with its optional `release` feature. Use private
directories on local storage, absolute paths, one trusted writer and new
output names. Use a managed build target outside the distribution.
The protected CLI is separate from Cargo's `--release` optimization flag.

```sh
cargo build --locked --manifest-path tools/assets/Cargo.toml --features release
```

Run `taktvale-assets release-help` for a machine-readable command list.
Commands return JSON. Check both process success and `ok`. Feed secrets
as **raw bytes** through a private pipe to stdin, in the indicated order.
Close the pipe immediately. Do not put keys in arguments, environment
variables, files in the project, build logs or shell history. The caller
owns key storage and delivery. There is no bundled secret or remote service.

| Arguments after `taktvale-assets` | Bytes on stdin |
| --- | --- |
| `release-public` | One signing seed. Pin the returned `publisher` independently. |
| `seal-pack PROFILE SOURCE INDEX_DIGEST NEW_FILE` | Base signing seed, then the content key if encrypted |
| `seal-mod PROFILE SOURCE INDEX_DIGEST PROTECTED_BASE NEW_FILE` | Mod signing seed, then the content key if encrypted |
| `check-release PROFILE FILE [--mod FILE]` | Content key if encrypted |
| `load-release PROFILE FILE BUDGET [--mod FILE] ID...` | Content key if encrypted |
| `window-release PROFILE FILE BUDGET [--mod FILE] ID OFFSET LENGTH` | Content key if encrypted |

1. Run [build-pack](../formats/pack/README.md#build-a-release) in private
   staging. Pin its `index_blake3_256` through the approved cook record.
   Verify product semantics and remove unwanted metadata before sealing.
   The tool preserves all selected payload bytes.
2. Pass that pin and the plain file to `seal-pack`. It fully verifies the
   input, writes to a new staging stream, verifies the result through the
   reader and publishes by hard link. The same [publication
   constraints](../formats/pack/README.md#build-a-release) apply. With
   the library, use an empty private staging stream and discard it on error.
3. For an approved overlay, cook an independent data-only pack with
   no dependencies or further replacements. Pass **its** index digest
   and the protected base to `seal-mod`. Do this on the publishing system.
   Mod authors do not need production keys. The CLI checks the base and
   mounts the result before publishing. A mod is tied to the base index,
   role, authority, game, target, revision and protection mode.
4. Run `check-release` on the exact staged files. Use `load-release` to
   inspect a dependency batch or `window-release` for a product-relative
   byte range. The two partial checks return `full_verified: false`.
   The CLI caps a request's staging budget and the total stored size of
   a mod separately at 256 MiB. Use both index pins for modded replays.
5. Distribute the protected file, inspected player, required runtime
   dependencies and [notices](../THIRD_PARTY_NOTICES.md). Keep the raw
   input pack and private release records out of the download.

## Read and verify

```rust
use std::fs::File;
use anyhow::{Context, Result, ensure};
use taktvale_pack::release::{Policy, Release};

fn load_table(file: File, policy: Policy, key: Option<&[u8; 32]>) -> Result<Vec<u8>> {
    let mut release = Release::open(file, policy, key)?;
    let batch = release.load(&[19], 2 << 20)?;
    let (product, bytes) = batch.iter().find(|(p, _)| p.id == 19).context("missing table")?;
    ensure!((product.id, product.kind, product.version) == (19, 4, 1));
    Ok(bytes.to_vec())
}
```

An open checks the Ed25519 signature and exact policy, length and
directory commitment. `load` verifies each required product. `window`
verifies only the intersecting product pages. Run the product decoder
and enforce semantic limits before committing game state. A successful
partial read does not certify unused bytes. Use `verify` to check
the complete file, including padding and any shadowed base data.

Call `mount_mod` with an explicit physical byte limit. The reader fully
verifies a proposed overlay and enforces the base's eligible IDs, leaf
rule, kinds and versions before switching. A failed mount keeps the
prior selection. Use `unmount_mod` to revert deliberately. Capture
`base_pin` and `mod_pin` before transferring ownership to a
[worker](../formats/pack/README.md#use-the-reader). An encrypted source
reserves one additional 65,552-byte buffer per mounted file, separate
from the plaintext staging budget and directory. Batch read counts
describe logical runs. Page authentication can split a run into several
physical reads.

A caller also keeps these rules:

* Call `read_key_pipe` before anything else reads standard input. Keep the
  fields in memory that is cleared on every exit, errors included. The
  function cannot tell who wrote to the pipe or who else can read it.
* Give `Publisher` an empty, seekable file that nobody else can read until
  the readback succeeds. Discard the file after any error.
* `Catalog` authenticates the list. Compare the digests of the player and
  the notices with it before use.
* Keep an installation unchanged from its verification until the player
  exits.

## Stage a native player

Run from a trusted build environment. Cargo can execute build scripts.
Use a separate empty distribution directory outside the Cargo target
and build directories. Do not pass signing or content keys to the build.
These commands take no keys. The builder runs `cargo` from PATH in the
package directory so the game's Cargo configuration and rustup overrides
apply. It ignores an inherited `CARGO` executable path. An explicit
`RUSTUP_TOOLCHAIN` still selects the toolchain. Relative Cargo home,
rustup home and output overrides use the original working directory.

```text
taktvale-assets build-player MANIFEST BIN [--omit-caller-locations] NEW_FILE
taktvale-assets check-player FILE
```

`MANIFEST` names the package's absolute `Cargo.toml`. `BIN` selects
one default-feature Rust binary. The builder selects the exact package
from Cargo metadata, even when the workspace defaults to other members.
Give `NEW_FILE` its platform suffix. Supported native builds are x86-64 Windows MSVC and
Linux GNU. The builder resolves the locked graph for that target and
runs a [release build](https://doc.rust-lang.org/cargo/reference/profiles.html#strip)
with incremental compilation and debug info disabled, symbol stripping
and [source path remapping](https://doc.rust-lang.org/rustc/remap-source-paths.html).
It uses `CARGO_ENCODED_RUSTFLAGS` to pass the flags, preserving existing
encoded flags or `RUSTFLAGS`. Supply any required project compiler flags
through those variables because they take precedence over
[Cargo configuration](https://doc.rust-lang.org/cargo/reference/config.html#buildrustflags).
The MSVC linker also gets
[`/DEBUG:NONE`](https://learn.microsoft.com/en-us/cpp/build/reference/debug-generate-debug-info?view=msvc-170).

The tool locates one Cargo artifact by package manifest, binary name and
kind. It inspects the PE64 or ELF64 image, rejects debug sections,
static symbols, PE CodeView references and common development paths,
then publishes just the executable after a byte check. The builder remaps local
packages, the Cargo source cache, vendored dependencies and build
directories. It checks the known roots for this machine, including their
canonical forms. The independent `check-player` scan has only the
file and the generic patterns. The CLI limit is 256 MiB. The receipt
includes the size and BLAKE3 digest. Retain a trusted copy for
comparison after transfer.

For offline crash triage, [retain a private linker map](player-symbols.md)
when packaging the player. Check it against the exact final image before
looking up a module-relative address.

### Reduce tracked caller information

Use `--omit-caller-locations` on the build command or set
`"omit_caller_locations": true` in a release plan. The default preserves
the project's settings. This opt-in passes
[`-Zlocation-detail=none`](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/location-detail.html)
to the pinned nightly compiler for target code. An unsupported compiler
fails the build. The tool never silently retries without the setting.

This removes filenames, lines and columns supplied by tracked Rust
caller sites. It changes panic output and what `Location::caller()`
returns. Check any game logic, diagnostics or logging that relies on
those values. Explicit `file!()` literals, user strings, native code and
precompiled libraries can still contain source information. Keep path
remapping, final scans and private crash diagnostics in place.

`build-player` and `check-player` include `source_markers`. The counts
in `rust_suffixes` and `remap_prefixes` match the literal byte
sequences `.rs` and `@tv-` respectively across the image.
Use them as signals when comparing two builds. Section names such as
`.rsrc` can contribute, and some locations use other encodings.
The counts neither identify files nor certify removal. A package
receipt records the request and `build_source_markers` for the compiled
player before optional code signing.

The scanner reports the byte offset, encoding and marker type without
printing the matched bytes. It treats ambiguous matches as errors.
For example, a build root of `/src` can also match a standard library
location. Use distinctive nested roots such as `/src/game` and
`/build/game`. A URL containing `/users/` can match the generic check.
Inspect the reported location in the private build before retrying.
There is no silent exception for an embedded path.

Loader symbols, unwind tables, [PE linker metadata](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format),
relative source locations and game strings may remain. The checks do
not recognize every path, string, asset or secret. Review actual release
contents, launch the staged build and record the final bytes. Preserve private
diagnostics outside the distribution if required. This command does
not sign the program or inspect all DLLs. The protected package command
binds the inspected executable digest to a signed catalog. It can
[sign and timestamp the staged player](player-signing.md) first.

## TVSEAL01 format

Use fixed offsets in bytes. Integers are unsigned little endian except
for the page number in the nonce. The publisher signs exactly the
168-byte body with [Ed25519](https://www.rfc-editor.org/rfc/rfc8032).

| Offset | Size | Field |
| ---: | ---: | --- |
| 0 | 8 | `TVSEAL01` |
| 8 | 4 | Mode 1 signed or 2 encrypted, role 0 standalone base, 1 mod, 2 base group or 3 add-on group, mod authorization 0 or 1, reserved zero |
| 12 | 4 | Cook target |
| 16 | 8 | Game ID |
| 24 | 8 | Revision |
| 32 | 8 | Inner pack length |
| 40 | 32 | BLAKE3 directory pin for the inner pack |
| 72 | 32 | Zero for a standalone base. A base group stores its nonzero u32 ID then 28 zero bytes. An add-on group uses the layout below. A mod stores the [parent commitment](release-updates.md#approve-a-mod). |
| 104 | 32 | Fresh random salt for encryption, zero for signed plaintext |
| 136 | 32 | Approved mod public key or zero |
| 168 | 64 | Signature by the pinned publisher for this role |
| 232 | variable | Inner pack in file order, plain or encrypted by page |

For [optional content](optional-content.md), bytes 72–75 hold the group
ID, byte 76 the kind (1 expansion or 2 language), bytes 77–79 zero,
bytes 80–83 the nonzero pack number and bytes 84–103 zero. Role 3
disables mod authorization. Base groups retain the original role 2
and their existing encoding.

The inner pack can use raw storage or [independent compressed pages](pack-compression.md).
Compression happens before sealing. The outer page number and tag cover
the stored stream, so an inner page can straddle two encryption pages.

The directory commits to product metadata, dependencies, digests and
page identities. The signed header is public. It reveals sizes,
identity, permissions and pins, so equal cooked content can be recognized.
Encryption covers the entire inner file, including the directory.
Derive a 32-byte file key with [HKDF-SHA256](https://www.rfc-editor.org/rfc/rfc5869)
from the content key and salt. The expansion info is the ASCII string
`TVSEAL01/ChaCha20-Poly1305` followed by the signed body. For every
65,536 bytes starting at inner offset zero, use
[ChaCha20-Poly1305](https://www.rfc-editor.org/rfc/rfc8439) with the body
as associated data and a nonce of four zero bytes followed by the
zero-based 64-bit page number in big endian. Append a 16-byte tag to
each ciphertext. The final page can be short. Always let the writer
generate a fresh salt, including for retries.

## Verification and trade-offs

Run the following with separate managed targets or an explicit private
`CARGO_TARGET_DIR`. The [external consumer](external-consumer.md)
also loads synthetic models from an encrypted pack through the public API.

```sh
cargo test --locked --manifest-path formats/pack/Cargo.toml --all-features
cargo test --locked --manifest-path tools/assets/Cargo.toml --all-features
```

A two-product synthetic pack of 2,100,612 bytes used 2,100,844 bytes
signed and 2,101,372 bytes encrypted. Windows and Linux writers produced
identical signed files and distinct encrypted files. Each read the
other's output, rejected a wrong key and matched both product digests.
OpenSSL independently verified the Windows header signature. The tests
also cover changes to signed fields, tags, page substitution, truncation,
incorrect mod permissions, residual development paths and failed publication.

Keep plain packs for independently pinned, editable workflows. Signing
only the directory commitment retains bounded access. Whole-file
authenticated decryption would require processing unused data. Per-page
tags add I/O and CPU work. New salts change ciphertext throughout a
rebuilt pack, so prefer signed plaintext when patch reuse matters more
than stored confidentiality. Group encrypted products by update cadence.
Measure actual patch size and load times on target hardware. This test
establishes byte counts and compatibility only.

[ring](https://docs.rs/ring/0.17.14/ring/) provides all three operations
in a version already in the repository. The network products retain
their [AWS-LC](https://docs.rs/aws-lc-rs/latest/aws_lc_rs/) provider.
Keeping the pack feature optional avoids requiring that network stack or
a native crypto build for plain readers. Using a maintained implementation
also avoids maintaining custom cryptographic primitives. The
[object](https://docs.rs/object/0.39.1/object/) parser stays in the
asset tool so games need no executable parser.
