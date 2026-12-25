# Controls and sound in the two Windows players

[Alder Reach](alder-direct.md) and the [Emberford player](bellback-stage.md)
use the same settings panel. Start a visible session. Press **F4** to see
the bindings for the current game. The session keeps running. Opening the
panel clears movement, and panel input cannot issue a game command.

| While the panel is open | Result |
| --- | --- |
| Left or Right | Change the effects volume by ten points. Zero mutes new cues. The default is 50. |
| Up or Down | Select an action. |
| Enter on an action, then a letter, Space, Tab or either Shift | Exchange two physical keys. The previous action on the destination key stays reachable. |
| Delete | Restore defaults for this session. |
| S outside a key exchange | Save the current settings for this game. Check the message on the panel. |
| F4 or Esc | Cancel a pending exchange and close. Unsaved changes last until exit. |

The commands in the guides use the default bindings. Follow the displayed
keys after a change. Movement uses physical positions, independent of text
input. Menu navigation and window commands stay fixed. The menu cannot
pause peers, change a save or discard pending network replies.

## What survives a restart

The Windows players read `%LOCALAPPDATA%\Taktvale\players\emberford.json`
for Emberford and `alder-reach.json` for Alder Reach. Each file is a versioned permutation
and volume setting up to 4 KiB. The files belong to the current Windows
user. Leave them out of kits, source projects and server backups. A bad
file uses defaults and disables saving for that session. Close the player,
back up the file and move it aside to recover.

An explicit save [locks](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock)
a stable sibling, checks the last observed bytes, syncs a stage file and
renames it. Two cooperating windows cannot silently overwrite an unseen
edit. Reopen a stale window before saving again. A closed process releases
its lock. The next writer can replace an abandoned stage. These checks
assume a trusted user directory on a local disk. They do not provide a
power-loss guarantee or protect against a hostile local writer.

## What reaches the game

The [shared menu](../viewer/src/player_services.rs) translates keys before
the existing input handlers run. Each game lists its own actions and draws
the same panel with its own HUD. A replay records the resulting commands.
Changing a key, the volume or the presence of an audio endpoint leaves the
command format, tick rate and server simulation alone. Hidden acceptance
runs and image capture use a silent in-memory profile.

Seven short generated effects cover selection, movement, gathering,
construction, hits, warnings and success. The expedition listens to new
events as playback advances. Seeking does not replay the skipped sounds.
The village reacts to receipts. The menu suppresses game cues while open
and gives feedback on settings changes. These signals supplement the HUD.

The Windows adapter uses the existing Windows bindings and the system
[XAudio2 engine](https://learn.microsoft.com/en-us/windows/win32/xaudio2/how-to--initialize-xaudio2).
A dedicated worker handles COM, eight source voices and device errors.
A bounded queue drops excess sounds. The worker skips cues older than
80 ms so a slow device open cannot replay a backlog. The seven immutable mono clips
stay live while the engine [reads their samples](https://learn.microsoft.com/en-us/windows/win32/api/xaudio2/nf-xaudio2-ixaudio2sourcevoice-submitsourcebuffer).
The worker [destroys the voices](https://learn.microsoft.com/en-us/windows/win32/api/xaudio2/nf-xaudio2-ixaudio2voice-destroyvoice)
before it releases the engine. The next cue detects a stopped worker.
Further cues can restart it after two seconds. Repeated failures double
the delay up to a minute and print one warning per outage. There is no
driver call per game tick. No sound module runs on Linux or on the server.

The previous players gave visual feedback alone. A separate mixer on
WASAPI would require device format and buffer management. A portable
audio library would add dependencies for a second output platform we
have yet to qualify. This choice bounds the queue and keeps audio out of
the renderer and headless tools. It trades portability for a small Windows
adapter. No latency, throughput or subjective listening advantage has
been established. Revisit the backend for streaming, spatial audio or a
second interactive platform.

## Verify on Windows x64

Use the [pinned compiler and managed targets](artifact-retention.md) and
the same SDK shader compiler as for the players. Run each player's normal
tests, then these focused checks in its managed build directory.

```powershell
cargo test --locked --manifest-path rhi/windows/Cargo.toml --features sound
cargo test --locked --manifest-path rhi/windows/Cargo.toml --features sound silent_pcm_reaches_the_device_and_drains -- --ignored
cargo test --locked --manifest-path rhi/d3d12/Cargo.toml --features stage warp_settlement_cutaway_keeps_the_target_and_measures_forward_metres -- --ignored
cargo test --locked --manifest-path viewer/bellback/Cargo.toml player_settings_readback -- --ignored
cargo test --locked --manifest-path viewer/alder-reach/Cargo.toml player_settings_readback -- --ignored
```

Each filtered command must report one passed test. A zero-test exit
does not qualify the adapter. The endpoint check queues silence. A real listening test is separate.
The rendering checks require hardware D3D12 and can write two PNGs when
`TAKTVALE_SETTINGS_IMAGES` names a fresh directory. Inspect both panels
and the world behind them. Also try `taktvale-alder --lean capture 0`
with a new output directory. An orbit view used to return the clear colour
behind the HUD. The settlement cutaway now measures forward distance
from world position and the camera matrix. Its WARP check compares the
foreground occluder, the retained target and depth at two distances under
one and four samples. The [project comparison](project-workflow.md)
exercises both players after packaging.
