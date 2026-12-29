# Sign a release player

Enable this on a trusted x86-64 publisher for PE players. The packager
builds the game, inspects the unsigned output, signs a private copy and
verifies the timestamped signature **before** it reads the asset keys or
signs the catalog. Signing the installed player later breaks its catalog
digest. Standalone `build-player` and plans without this option keep their
existing behavior.

## Configure the publisher

Add `"code_signing"` to the [release plan](release-updates.md#publish).
Its value is the absolute path to a separate private JSON file. Fill in
the following fields with approved values.

```json
{
  "version": 1,
  "tool": "<absolute path to the installed signing executable>",
  "certificate_thumbprint": "<40 hexadecimal digits>",
  "timestamp_url": "https://time.invalid/service"
}
```

Use the [platform signing utility](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool)
with support for the following switches, including `/sha1` on verification.
Check the installed tool's help. Pin the executable in an access-controlled
SDK installation. The tool and plan are trusted code inputs. Never accept
these paths from the distribution. Do not supply a password, private key
file, automatic certificate selection or additional arguments.

Provision the code signing identity in the publishing user's personal
store, with private key access through its provider. The thumbprint is
the public certificate selector used by the tool. File and RFC 3161
timestamp digests both use SHA-256. Configure an approved HTTPS endpoint
with a simple host and path, no port, credentials, query or fragment.
Signing contacts that endpoint. Trust verification may require network
access under local certificate policy. Confirm service terms and costs
before starting.

```text
sign /fd SHA256 /tr URL /td SHA256 /sha1 THUMBPRINT PLAYER
verify /pa /all /tw /sha1 THUMBPRINT PLAYER
```

Run the usual `package-release`, including through `with-keyset`. Check
exit success, `ok`, `full_verified` and `code_signature.verified`. A
warning, including a missing timestamp, fails the operation. The tool
receives closed stdin. Its diagnostic streams are suppressed. Diagnose
failures in private staging. Exit 2 denotes a warning. Do not ship the
settings or private reports.

New signatures request SHA-256 and an RFC 3161 timestamp. Verification
checks the publisher, embedded signature and timestamp under the host
trust policy. It does not independently enforce the digest algorithms
or timestamp protocol on previously signed inputs. Start from a clean
build when adopting a new policy. Only reuse releases issued under it.

## Check an update

Use `--previous` with an authenticated installation produced under the
same policy. Before compiling, the packager checks the previous signing
mode and verifies any previous signature under the configured identity.
It builds the current player even for an asset-only change. It compares
the linked image with the catalog-pinned previous file. For an exact
match it stages the old signed bytes, verifies those bytes again against
the configured certificate and requires the previous whole-file digest.
This preserves the original timestamp and keeps the player out of the
update. Verification failure stops publication. A changed build gets a
fresh signature. Use a clean build to enable or disable signing.

For a planned certificate renewal, set `certificate_thumbprint` to
the new identity and supply `previous_certificate_thumbprint` with
the different, still trusted old identity for this update only. The
publisher verifies the previous player against the old certificate and
always signs the current build with the new one. This keeps asset reuse
available. Remove the previous selector for subsequent updates.
If the old signature no longer verifies, use a clean build.

The comparison accepts an aligned unsigned PE32+ image and a signed
image with a single terminal, eight-byte-aligned
[certificate table](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#the-attribute-certificate-table-image-only).
It excludes exactly the checksum field, certificate directory entry and
appended certificate. Linker timestamps, section padding, overlays before
the certificate and other metadata participate. This deliberately
conservative comparison avoids treating a changed program as reusable.
It cannot establish signer trust. The platform performs that check.
The release catalog binds the entire final file, including all excluded
bytes. The reader bounds the outer signed-data sequence and accepts
only zero alignment padding up to seven bytes. No additional signer
or receipt file ships in the installation.

Require `code_signature.reused` for an unchanged player and compare
`code_signature.blake3_256` with the result of this independent check.

```text
taktvale-assets check-code-signature SETTINGS FILE
```

Use the same trusted settings on the installed executable after
[full inspection](release-keys.md#final-inspection). This command takes
no key input. The package integrity and launch commands verify the
catalog digest. They do not rerun platform trust evaluation.

## Evidence and limits

[Tests](../tools/assets/src/release/signing/tests.rs) use synthetic
headers and a test signer to check reuse, changed builds, malformed
tables, timestamp policy and failed verification. A local test signed
a disposable fixture with a temporary certificate and a loopback time
authority. This direct tool test used a loopback URL outside the HTTPS
configuration path. The timestamp response verified independently. The native
verifier and the inspection command rejected the untrusted issuer. No
trusted production chain, provider or external time authority was tested.
