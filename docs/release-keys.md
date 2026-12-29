# Issue and retire release keys

Use `taktvale-assets` with the `release` feature on a trusted machine.
Start with the [package plan](release-updates.md). For encrypted releases,
a broker can give the tool a wrapping key for a single role through a
private binary stdin pipe. The broker controls which game, target,
generation and exact profile are authorized. The vault, broker and
protected installation directory are deployment requirements.

## Issue the first generation

1. Allocate a game ID, cook target and starting release revision. Use
   nonzero decimal integers. Ask the vault for **two independent random
   32-byte wrapping keys**. Give the publishing key to the offline
   publisher. Restrict the runtime key to the runtime broker. Keep both
   out of the depot, arguments, environment, build logs and project.
2. Have the provisioning process write both wrapping keys to the tool,
   publishing first, then close the pipe. Run the following in a private
   directory with restricted access and a fresh output name.

   ```text
   taktvale-assets new-keyset GAME TARGET FIRST_REVISION NEW_DIRECTORY
   ```

3. Require exit success, `ok` and `readback_verified`. Compare the
   returned public authority with the intended identity. Keep
   `publisher.tvkey` on the publishing system. Provision `runtime.tvkey`
   separately to the runtime broker. Pin `authority.json` and the exact
   approved `profile.json` through an authenticated, rollback-resistant
   channel outside the package. Back up envelopes and wrapping keys
   separately. Never distribute the generated directory as a unit.

The new directory contains no plaintext secrets. Generation one starts
with replacement mods disabled. The publisher can approve a distinct mod
authority in the trusted profile under the [usual rules](release-protection.md).
The tool never gives a mod publisher the base signing key. Use a player
integration that carries this additional trust for such releases.
The fixed launch message below rejects profiles with a mod authority.

## Package and run

Pass **one** wrapping key to each invocation. No newline or trailing data.
Use absolute local paths. These examples abbreviate
`taktvale-assets with-keyset AUTHORITY` as `managed`.

```text
managed PUBLISHER_ENVELOPE package-release PROFILE PLAN NEW_DIRECTORY
managed PUBLISHER_ENVELOPE package-release NEXT_PROFILE PLAN --previous REVISION INSTALL NEW_DIRECTORY
managed RUNTIME_ENVELOPE audit-package PROFILE INSTALL
managed RUNTIME_ENVELOPE prepare-depots PROFILE PLAN RELEASE preview
managed RUNTIME_ENVELOPE check-depots PROFILE PLAN RELEASE preview
managed RUNTIME_ENVELOPE prepare-depots PROFILE PLAN RELEASE candidate
managed RUNTIME_ENVELOPE check-depots PROFILE PLAN RELEASE candidate
managed RUNTIME_ENVELOPE check-delivery OLD_PROFILE OLD_PLAN OLD_RELEASE NEW_PROFILE NEW_PLAN NEW_RELEASE RECORD
managed RUNTIME_ENVELOPE check-package PROFILE INSTALL
managed RUNTIME_ENVELOPE apply-update NEXT_PROFILE REVISION INSTALL UPDATE NEW_DIRECTORY
managed RUNTIME_ENVELOPE launch-package PROFILE INSTALL -- advance 180 --resume SAVE
```

For [optional content](optional-content.md), use the add-on authority and
publisher envelope for `package-addon`. Use its runtime envelope for
`check-addon`, `apply-addon-update`, `prepare-addon-depot`,
`check-addon-depot` and [`check-addon-delivery`](optional-delivery.md).
Each pack profile in a delivery check must meet the current authority's
minimum revision. The runtime envelope is opened once. These operations
read the trusted base profile and metadata without receiving a base key.

For a new revision in the same generation, increment the trusted profile
revision. Do not change the game, target, publisher or protection mode.
Keep input directories immutable to all writers throughout checking,
auditing, updating and launching. The signed catalog must match the
exact selected profile. A launch requires a verified, encrypted
installation and a player that implements
the [private launch protocol](protected-crossing.md#what-ships).
The tool runs the exact installed player with the installation as its
working directory. It passes the revision, public key and content key
through a new pipe, closes the pipe and waits for the exit status.
It discards player output and reports JSON with the exit status on failure.
It passes only selected system, profile, temporary, locale and desktop
variables. The broker must run in a clean environment, check these paths
and the system library search path, and supply trusted arguments.
Keep the installation read-only until the player exits.

The direct commands with raw key input remain available to trusted
integrations. They have no knowledge of an operator's revocation policy.
Do not expose them as a fallback from a failed managed command.

## Rotate or revoke

```text
taktvale-assets retire-keyset AUTHORITY NEW_AUTHORITY_FILE
taktvale-assets rotate-keyset AUTHORITY FIRST_REVISION NEW_DIRECTORY
```

Retirement needs no secret. Publish the new authority to stop all
managed operations with this generation and withdraw access to the old
vault keys. A retired authority can still serve as input to rotation.
For rotation, supply two new independent wrapping keys as for issuance.
Choose a starting revision higher than every released revision for this
game and target. The tool can check only the previous authority's floor.
It issues both new game keys and advances the retirement boundary.
Publish a clean installation and test saves with the new runtime envelope
before activating the new authority and profile. Do not carry old seals
across the boundary.

Neither command overwrites old trust or updates a remote service.
An old authority plus old key material can still operate offline. Retiring
a key cannot remove a copy from a previously authorized machine. Protect
the authority from replacement and remember the latest generation outside
the update directory. For emergency rollback within a generation, the
broker must explicitly approve an earlier profile above or at the floor.
To restore older content after revocation, republish it with the current
generation and a fresh revision.

## Final inspection

`package-release` verifies the entire staged installation and inspects it
before publishing. `audit-package PROFILE INSTALL` repeats these checks
using the same input as `check-package`. Require `ok`, `full_verified` and
the expected `audited_product_bytes`. The count covers logical product
bytes once, independent of window overlap. Use `check-package`
for routine full integrity checks.

- The signed allowlist excludes extra DLLs, debug files, local settings and
  directories. The native [player checks](release-protection.md#stage-a-native-player)
  cover executable format, symbols, development sections and common path
  markers. Exact build roots are checked during compilation only.
- The scanner inspects the player, notices and each verified product in
  plaintext. It checks common private-key headers, envelope magic, selected
  credential markers, rooted development paths and raw or hexadecimal forms
  of keys supplied to this operation. A runtime check cannot scan for the
  publisher seed. The error identifies the component or the group, product
  and inspected window offset. The content check allows ordinary URL
  routes like `/users/` and a bare PDB suffix, and treats a Cargo cache
  component as suspicious anywhere. The player retains stricter
  rules. Errors omit matching data. Review flagged inputs
  privately and rebuild from approved sources.
- Product reads use 1 MiB blocks and 128 bytes of lookahead. The budget
  includes one extra verification page. This extra pass on the publisher
  keeps secret scanning out of ordinary gameplay. It cannot recognize all
  paths, credentials, encoded or compressed content. Audit source selection
  and independently verify the final store input.

## Design and evidence

The publisher generates a fresh Ed25519 seed and content key with the
operating system random source. The runtime envelope contains only the
content key. Each envelope authenticates the magic `TVKEY001`, role,
game, target, generation, publisher public key and a fresh 32-byte salt.
HKDF-SHA256 derives a one-message key from the role's high-entropy vault
key, salt, domain label and identity. ChaCha20-Poly1305 uses a fixed
nonce for that unique key. Do not reuse a salt with the same key and
identity. These inputs must never be passwords.

This keeps the [key separation and storage boundary](https://cheatsheetseries.owasp.org/cheatsheets/Cryptographic_Storage_Cheat_Sheet.html)
independent of a particular cloud. It reuses the pack's
[HKDF](https://docs.rs/ring/0.17.14/ring/hkdf/struct.Salt.html) and
[authenticated encryption](https://docs.rs/ring/0.17.14/ring/aead/struct.LessSafeKey.html)
implementation. A non-exportable signing service would reduce exposure
to the publisher process and requires a separate signer interface.
This local tool does not implement a trust distribution protocol such as
[The Update Framework](https://theupdateframework.github.io/specification/latest/).
The broker is responsible for freshness, authorization and custody.

Run the release tests and the [game rehearsal](protected-crossing.md).
They use disposable keys and check altered envelopes, role confusion,
withdrawn trust, changed profiles, reconstruction and a new generation.
They do not exercise an external vault or store.
