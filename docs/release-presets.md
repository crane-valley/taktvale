# Select a release preset

A game can pin an expected protection policy and a few build choices in
one field. In the [package plan](release-updates.md#publish), set
`"preset": "encrypted_paged"` or choose another row below.
Keep the independent [trusted profile](release-protection.md) and its
publisher key. A preset cannot create a signing authority, enable
untrusted mods or change the protection expected by an installed player.

| Preset | Required protection | Separate mod publisher | Compression | Omit tracked caller details |
| --- | --- | --- | --- | --- |
| `signed` | signed | absent | none | no |
| `signed_mods` | signed | required | none | no |
| `encrypted` | encrypted | absent | none | yes |
| `encrypted_mods` | encrypted | required | none | yes |
| `encrypted_paged` | encrypted | absent | paged | yes |
| `encrypted_paged_mods` | encrypted | required | paged | yes |

All rows use signed groups and a signed catalog, player path remapping
and stripping, and the final package audit. Signed groups allow reading
the data without a content key. Encrypted groups require the matching
runtime key. The preset does not choose a key or change the order of
[key input](release-keys.md).

- Pick a row with `_mods` only if the profile already names an independent
  mod publisher and the game has a compatible loading path. The fixed
  launch protocol does not carry a mod authority. A mod still requires
  [review and a separate signature](release-updates.md#approve-a-mod).
- [Paged compression](pack-compression.md) requires the right player
  features. Unchanged raw groups can be reused and individual pages can
  stay raw. The package report lists which groups actually used pages.
- [Omitting tracked caller details](release-protection.md#reduce-tracked-caller-information)
  can change diagnostic output and code that inspects locations. Rehearse
  the game before switching. Windows [code signing](player-signing.md)
  and [private symbol archives](player-symbols.md) are independent,
  explicit choices in every row.

## Preview before building

Run the release tool locally with no key input.

```text
taktvale-assets release-help
taktvale-assets release-settings PROFILE PLAN
```

The first command lists the available presets. The second reads only
the profile and plan. It checks their format, game and protection
settings. It prints numeric game, target and revision identifiers and
the resolved `settings`, including whether code signing and a private
archive were requested. The `mod_authority` field says `required` or
`forbidden` for a preset, and `present` or `absent` in manual mode.
Compare `publisher_blake3_256` and `mod_publisher_blake3_256` with
trusted records. Each fingerprints the raw 32-byte public key. The
second is null when mods are disabled. The preview never opens the
signing configuration, runs
a build, checks the referenced assets or verifies player compatibility.
Complete those checks by running `package-release`. Compare the game,
target, revision and `settings` with the preview and retain the final
report. With managed keys, the packaging command also checks the
authority before opening the envelope. For an invalid plan, check
field spelling, types and the table in `release-help`. Parse errors
omit plan contents to keep private inputs out of reports.

Omit the preset to keep the existing manual mode. Without a preset the
plan defaults to `compression` set to `none` and `omit_caller_locations`
set to `false`. Use manual settings for other combinations. A present
preset must be a listed string. Explicit options that repeat the row
are accepted. An unknown name, null value, incompatible profile or
conflicting option fails before compilation and key input.

For an update, preview each plan against its own profile. A mode or
authority transition may require a fresh base. Follow the [update
procedure](release-updates.md) and keep the previous installation,
profile and compatible keys for rollback.
