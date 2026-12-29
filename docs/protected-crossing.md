# Rehearse a protected game update

Build [Timber Crossing](timber-crossing.md), play part of a mission,
replace the camera settings and finish the same run on the updated game.
The [release test](../tools/assets/tests/release/crossing.rs) acts as a
temporary trusted launcher. It creates throwaway keys and uses the public
mission, a scene and a short generated sound. It needs no store account.

## Run it

Use a trusted checkout, the pinned compiler and an absolute, private
`CARGO_TARGET_DIR` outside the source and temporary release directories.
Use the [managed Cargo launcher](artifact-retention.md) for repeated
runs. The disposable Linux CI checkout can reuse its private
`action/target` directory for the nested player build when no custom
target is set. In the repository root, fetch the locked player dependencies once.
The packaging subprocesses run offline.

```sh
cargo fetch --locked --manifest-path viewer/timber-crossing/Cargo.toml
cargo test --locked --manifest-path tools/assets/Cargo.toml --features release --test release -- --ignored --exact --nocapture package::crossing::portable
```

Check that **one** test ran and passed. The portable run supports
x86-64 Linux GNU and Windows MSVC. It uses the real simulation,
landscape, actors and HUD without opening a window. On Windows install
the [graphics prerequisites](windows-renderer.md) even for a portable
build. Replace the last test name to check rendering.

| Test | Checks |
| --- | --- |
| `package::crossing::warp` | D3D12 software rendering. Compare the previous, updated and clean images. |
| `package::crossing::desktop` | Hardware D3D12, the same image comparisons, ten hidden frames, one audio submission and a second save and resume. Requires an audio endpoint. |

To play, set `TAKTVALE_PLAY_CROSSING=1` for the desktop test only.
It opens the recovered game at turn 60. Use the
[normal controls](timber-crossing.md#play-and-photograph-a-take)
and close the window to continue the automated checks. The scratch
game, keys and progress expire with the test. An audio submission
checks that XAudio2 accepted a buffer. Listen locally to check the mix.
Interactive play opens the audio device in parallel. It continues
and reports `cue_unavailable` if the device cannot accept the cue.
The desktop test requires a successful submission in `smoke --sound`
before the hidden window writes its save.

The existing Linux CI job selects the portable run on relevant changes
and full verification. The normal player stays the default Cargo run
target and retains its editing commands even with all features enabled.

## What ships

The [plan](release-updates.md#publish) chooses
`taktvale-crossing-protected` with `protected-player`. Only that
entry point is packaged. It accepts no loose mission, authoring command,
network session or mod. It opens the signed catalog beside its executable.
Game 7101 uses target 1 for Windows and 2 for Linux. Each encrypted
group contains one non-replaceable product with ID 1, version 1 and
kind equal to its group ID. Each sealed file must fit in 1 MiB,
including the index and authentication data.

The plan uses the [encrypted_paged preset](release-presets.md).
The rehearsal compares the preview with the applied settings, then
checks [paged compression](pack-compression.md). The rehearsal
checks both JSON groups actually use this representation. It checks reuse
of the unchanged seals after a camera edit and compares a clean run
with the updated game. The rehearsal uses the repository's
`THIRD_PARTY_NOTICES.md` as a local test input.
Assemble and approve complete license texts before distributing a player.

The plan also [omits tracked caller details](release-protection.md#reduce-tracked-caller-information).
The report includes counts of remaining source markers in the built
player. Each build uses a separate temporary [private function map](player-symbols.md).
The test verifies the first two receipts against the installed images,
then exercises the same save and rollback flow. The report includes the
number of code symbols in the second map. The [panic check](player-symbols.md#check-a-panic-trace)
uses that map on the reconstructed installation before resuming play.
Expect `panic_lookup.matched_frames` to be 2. No symbol names or runtime
addresses are reported. The check requires access to the child process's
`/proc` entry on Linux or the system PowerShell on Windows.

| Group | Content | Limit |
| --- | --- | --- |
| 1 | Four-seat mission | 128 KiB |
| 2 | Scene with camera | 16 KiB |
| 3 | Mono 48 kHz signed little-endian PCM16 | One second |

The launcher runs `check-package` against a trusted profile before
executing the game. Keep the verified directory immutable throughout
launch. A player cannot authenticate its own executable before it runs.
Supply exactly 72 bytes on a private stdin pipe, then close it. Send the
approved revision as an eight-byte little-endian integer, the 32-byte
publisher public key and the 32-byte content key, in order. Never send
the signing seed to the player. Never derive trust from the downloaded
catalog. The rehearsal also tests [managed envelopes](release-keys.md)
with temporary wrapping keys. It checks that a retired authority or a
wrong key prevents a save. It checks the issued identity, pins a profile
outside the key directory and uses it to run `launch-package`. It compares the new save at turn 120 byte for
byte with the same run through the original launch protocol. No external vault or
entitlement service is involved. See [key handling and limits](release-protection.md).

Use `advance TICK` to reach an absolute turn or `play` to open the
Windows player. `advance` accepts `--input SEAT ACTION` for the first
turn. Both accept `--save FILE` and `--resume FILE`. Specify absolute
paths in a separate writable directory. Saves use a fresh name. The
player records progress and replay inputs, omits the mission and checks
the checkpoint against the installed mission on resume. These saves
are user data. They are neither encrypted nor evidence of fair play.

## Checks across releases

1. Verify the complete first release. Override an order for seat 1
   at turn 7. Keep a reference to turn 180 and save another run at 60.
   The recorded inputs must differ from the unedited guide.
2. [Plan groups](asset-grouping.md) for the same objects with unique
   inventory IDs. Verify that the camera edit leaves the other list
   unchanged. Publish the edit with the player's fixed group-local IDs.
   Generate and recheck the
   [three required depot scripts](depot-builds.md) for both versions offline.
   Place the base in its own directory and reserve a fourth depot for
   the [optional expansion](optional-depots.md).
   The second depot carries group 2. The third stays unchanged.
   Reject a new manifest for that unchanged depot. Check a
   [synthetic delivery record](delivery-measurements.md) against
   both candidates. Require exactly the catalog
   and group 2 in the update. Refuse a truncated group and a staging budget one
   byte too small. Leave an abandoned staging directory untouched.
   Verify that the old game still runs. Retry in a
   fresh stage and compare every file with a full installation.
3. Resume to 180 and compare input and simulation hashes. Require
   the camera projection to change even in the portable run. In the
   Windows rendering tests, the edited view must differ from the old one
   and match the clean installation in both RGBA and PNG bytes.
4. Save again at 120. Explicitly authorize the previous profile to
   reopen that save. Reject the old installation under the newer
   profile, a changed input history and a save carrying a mission.
5. Publish a fresh release under a new signing and content key pair.
   Reject each old key independently and finish the same run.

During step 3, publish the mission and scene again as an independent
expansion with fresh keys. Change the camera in just that pack, reuse
its mission group and check the preview and candidate at both revisions.
Check a [fixture record](optional-delivery.md) with the three fixed base
manifests and one updated pack. Reject it if any base manifest changes.
Reconstruct the new pack beside the restored player. Read back the
updated scene through the add-on catalog. Run the same save with the
pack present and again after removing it. The base installation,
simulation and view hashes must remain unchanged. This tests optional
data access and isolation. The sample player does not select an
expansion or implement an entitlement service.

The `expansion` report gives the pack's full and changed-file totals in
bytes. It excludes the base, scripts and receipts. No upload occurs.

The local expansion held 10,897 bytes on Windows and 10,833 on Linux.
The notice file accounted for the difference (9,024 bytes with CRLF
and 8,960 with LF). On each target the camera edit replaced the
catalog and group 2 for 1,005 bytes in total. Group 1 and the notices
stayed unchanged. The separate base trial replaced a catalog with one
more group record and the same scene data for 1,049 bytes.

The report gives staged file sizes, patch file bytes, elapsed
`apply_ms` for verification and reconstruction, and `resume_ms`
for a separate process that resumes and finishes. These are local
measurements. Store delivery, download compression, filesystem
allocation and production key custody require independent checks.
