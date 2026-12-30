# Player settings on Windows

[Alder Reach](alder-direct.md) and the [Emberford player](bellback-stage.md)
share a settings panel. In a visible session press **F4**, **Menu** on Xbox
or **Options** on DualSense. Use **Tab** or a shoulder button to switch
between Controls and Preferences. You can also click a tab.

The session keeps running while you edit. Opening the panel clears held
actions. Panel input cannot issue a game command. Changes take effect
immediately. **Save** them before exiting to keep them across restarts.

| Action | Keyboard or mouse | Xbox | DualSense |
| --- | --- | --- | --- |
| Move the selection | Up, Down or wheel | D-pad or left stick | D-pad or left stick |
| Adjust a preference or the effects volume | Left, Right or click | Left or right | Left or right |
| Rebind a selected action | Enter or click its key column, then a physical key | A, then a button | Cross, then a button |
| Save outside an exchange | S | Y | Triangle |
| Reset all settings for this session | Delete | X | Square |
| Close, including during a button exchange | F4, Esc or right click | Menu | Options |
| Quit from Preferences | Confirm Exit twice | A twice | Cross twice |

Closing the panel cancels a pending exchange. B or Circle also closes the
panel except while choosing a new pad button, when it assigns that button.

Keyboard rebinding swaps physical positions from A through Z, Space, Tab
or either Shift. Pad rebinding swaps button slots separately, including
a modifier plus a face button. Opening settings, movement on the left stick
and camera motion on the right stick stay available. Changing a binding
keeps the displaced action reachable. Use the key or pad column to check
the result. After a change follow the panel in place of the default keys
printed in each guide. Effects start at 50%. Zero mutes new cues.

## Display, timing and focus

| Preference | Choices | Effect |
| --- | --- | --- |
| Display | Windowed (default) or borderless fullscreen | Fill the current monitor without changing its display mode. Return to the previous window placement. Defer changes on hidden or minimized windows. |
| When out of focus | Pause (default), keep running or limit to 15 FPS | Stop local time and repeated draws, continue at normal speed, or keep simulating while drawing less often. |
| FPS limit | Game default, 30, 60 or 120 | A lower game or background limit still applies. It does not change the 60 Hz simulation. |
| UI text size | 100%, 115% or 130% | Scale the panel and gameplay labels separately from the scene. Fit long labels to the row. |
| Camera sensitivity | 50% to 200% in steps of 25% | Scale mouse drag and right-stick camera motion. |
| Camera drag and LT / L2 | Hold or toggle | Apply to the player's camera drag button and the pad modifier. |

The menu releases held inputs, drag and modifier state on focus loss.
An explicit pause survives a focus change. A minimized or occluded window
does not need a paint event to keep time in either running mode. The
players discard suspended time on resume. A local preference cannot stop
a remote party or server. Online clients keep servicing replies with
released controls. The world may have advanced while the view was paused.

Target Windows 10 22H2 and Windows 11 on x64. The D3D12 stage requires a
hardware device at feature level 11.0 or higher and [Shader Model 6.0](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_feature_data_shader_model).
Device creation alone does not establish shader support. Try hardware
adapters in the existing performance order and check the required shader
model before creating queues and pipelines. Keep explicit WARP tests
separate. The general capability report can still inspect a lesser device.

The [swap chain](../rhi/d3d12/src/surface.rs) uses flip discard and
disables automatic DXGI Alt+Enter. With a compatible display configuration
the [flip model](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/for-best-performance--use-dxgi-flip-model)
can bypass composition in a borderless window. No exclusive mode is offered.
Revisit it if a particular driver and display show a repeatable advantage
in frame times or latency with the same resolution, refresh, sync policy
and workload. The window tests do not measure scanout or prove a speedup.

Inspect the installed executables with `dumpbin /dependents` on the build
machine. The Windows [kit builder](../viewer/examples/playkit/main.rs) sets
`+crt-static`. Neither x64 kit player imports `VCRUNTIME140.dll` directly.
Ordinary development builds can depend on it. If the shipping binaries
need the shared [x64 runtime](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170),
select a version at least as recent as the build tools in Steam's
[Common Redistributables](https://partner.steamgames.com/doc/features/common_redist).
Test first launch and an offline restart on a clean Windows installation
without a developer SDK.
[XInput 1.4](https://learn.microsoft.com/en-us/windows/win32/xinput/xinput-versions)
and [XAudio 2.9](https://learn.microsoft.com/en-us/windows/win32/xaudio2/xaudio2-versions)
are Windows components on both target versions.

## One controller per local player

| Setting | Input for a pad that both show | Button names |
| --- | --- | --- |
| Automatic | XInput | Follow the selected input |
| Xbox / XInput | XInput | Xbox |
| DualSense | Native DualSense | DualSense |
| DualSense / Steam Input | XInput | DualSense even through translation |

The last active input changes the prompts. The pad used last is the only
active one, so a second pad can stay connected, for example to charge.
Press a button on the other pad, or push a stick more than half way, to
change over while the first is at rest. A translator can show the same pad
twice. Presses within 50 ms of each other count as one pad, and the setting
picks the input. For this reason the first press on the other pad can take
50 ms longer. [Last-used pad](adr/0003-last-used-pad.md) gives the reasons.

Leave sticks and buttons at rest after connecting a pad. A keyboard and pad
can hold the same action. It ends when both release it.

Use the left stick to move and the right stick to orbit. With LT or L2
active, the shoulder buttons zoom. Up, right, down and left on the D-pad
with that modifier send 1, 2, 3 and 4 for seats or camera shots. Modified
stick clicks step backward or forward in the expedition replay. Modified
RT or R2 steps a paused village recording. The game still controls when
those commands are legal. On the expedition board use left or right to
select, A or Cross to depart and Y or Triangle to follow the guide.

The optional `player` feature in [taktvale-windows](../rhi/windows/src/player.rs)
provides language selection, activity policy and controller states without
a game, window toolkit or renderer dependency. On Windows, create
`Controllers` once on the message-pumping UI thread, sample while focused,
and reset on focus loss. The two sample players use [XInput](https://learn.microsoft.com/en-us/windows/win32/xinput/getting-started-with-xinput)
and a foreground [Raw Input](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerrawinputdevices)
receiver for Sony USB and Bluetooth gamepad reports. The receiver leaves
an existing gamepad registration alone. A host that owns registration can
pass reports to `State::dualsense` and every pad it knows to `Seat`, which
picks one.

XInput alone cannot distinguish a translated PlayStation pad. Native input
adds a small report parser and requires testing USB, basic and enhanced
Bluetooth separately. The [SDL driver](https://github.com/libsdl-org/SDL/blob/main/src/joystick/hidapi/SDL_hidapi_ps5.c)
is a reference for those formats. The adapter does not change device mode,
drive haptics or implement adaptive triggers. A broader controller library
or the [Steam Input API](https://partner.steamgames.com/doc/features/steam_controller)
may be preferable for more devices, native glyph lookup and action sets.
The sample's Steam Input choice uses translated gamepad input and manual
labels. It does not install a Steamworks binding or publish an official layout.

## In a game with its own window

A game that opens its window with [taktvale-windows](../rhi/windows/src/window.rs)
and without winit gets these parts for its settings. The two sample players
use the same bindings and frame limit. The list of actions, the pages and the
settings file belong to the game, see [player settings](adr/0004-player-settings-layers.md).

| Setting | Part |
| --- | --- |
| Key and pad bindings | [`Bindings`](../shell/src/bind.rs) for `Key` or `Button`, one table for each |
| Names in the settings file | `name` and `named` of [`Key`](../shell/src/lib.rs) and [`Button`](../rhi/windows/src/player/pad.rs) |
| Names in prompts | `Window::printed` for keys, `label` or `symbol` for buttons |
| Full screen | `Config::full` at the start, `Window::set_full` later |
| Frame limit | [`Beat`](../shell/src/beat.rs) with the wait of `Shell::next` |

Every action has one input from the start, and binding an input that is in
use swaps the two. Save only `changes` and bind each of them on fresh
defaults when loading.

```rust
let mut keys = Bindings::new(&[Key::W, Key::S, Key::E]);
for (action, name) in saved {
    if let Some(key) = Key::named(name) {
        keys.bind(action, key);
    }
}
```

`Bindings` numbers its actions. Give them names in the file, so that a later
version can reorder them. The table stays complete when that version has other
defaults or fewer actions. Decide in the game which keys may be bound and keep
the one that opens the settings out of the table.

A `Key` is a place on the keyboard. `printed` gives the character that the
current layout has there, such as A for `Key::Q` on AZERTY. Ask again when
you draw a prompt, because the player can switch the layout. For letter keys
Windows [answers](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-mapvirtualkeyexw)
with a Latin letter on every layout, also on a Russian one. The game names
Space, Tab, arrows and the numeric keypad itself.

`set_full` covers the monitor that the window is on, without an exclusive
mode or a change of the resolution. The new size arrives as `Event::Resized`.
Going back restores the size, the place and a maximised window. Alt+Enter
does nothing by itself. The game gets both keys and can call `set_full`.

`due` says when the next frame may start and `began` notes that it did.
`None` means at once, before the first frame and without a limit.

```rust
let wait = beat.due(limit).map_or(Duration::ZERO, |due| {
    due.saturating_duration_since(Instant::now())
});
match shell.next(Some(wait)) {
    Some(event) => handle(event),
    None => {
        beat.began(Instant::now(), limit);
        draw();
    }
}
```

A wait of `next` or `next_or` uses a [high-resolution timer](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw).
On the development PC it ended 0.3 to 0.6 ms after its deadline while a core
was free. An event ends it at once. Without such a timer it can end one tick
of the system late, up to 15.6 ms.

## Menu languages

An explicit choice wins. **System** uses an optional storefront hint,
then the Windows user locale, then English. A launcher can supply
`TAKTVALE_STEAM_LANGUAGE` from [GetCurrentGameLanguage](https://partner.steamgames.com/doc/api/ISteamApps#GetCurrentGameLanguage).
Only the exact [Steam API keys](https://partner.steamgames.com/doc/store/localization/languages)
match that hint. Windows regional and script variants are resolved separately.

| Catalog | Language tag | Steam API key |
| --- | --- | --- |
| English | en | english |
| Japanese | ja | japanese |
| Simplified Chinese | zh-CN | schinese |
| Traditional Chinese | zh-TW | tchinese |
| Korean | ko | koreana |
| German | de | german |
| French | fr | french |
| Spanish (Spain) | es-ES | spanish |
| Portuguese (Brazil) | pt-BR | brazilian |
| Russian | ru | russian |

Each [menu entry](../viewer/src/player_services/strings.rs) has a fixed
column per language. The action count uses the generated `ActionCount`
message in the [shared catalog](../viewer/src/player_services/common.tsv)
and each language's integer
[plural rules](https://www.unicode.org/cldr/charts/49/supplemental/language_plural_rules.html).
The same selection applies to [gameplay and HUD messages](game-localization.md)
including objectives, recipes and session feedback. The expedition
waypoint keeps one fractional digit below ten metres. The conversation
header in both games uses the same [number rules](game-localization.md#decimals-and-ordinals)
to display the current page in the selected language. Choose **Field notes**
with F1, right stick press or a click while the menu is open to read the
[localized conversations](game-localization.md#dialogue-layout). Navigate
with the D-pad, arrows or page buttons. Escape or the east face button
returns to the menu. Launchers, command
output and player-authored titles are separate from these catalogs.

The original stroke font cannot cover these scripts. The Windows adapter
rasterizes short left-to-right labels with installed UI fonts into a
private [DIB](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-createdibsection).
Missing glyphs fall back to English by row and finally to stroke text.
Install appropriate optional fonts to qualify East Asian languages. No
font files are redistributed. The panel and game share a cache of up to
128 label masks and 262,144 horizontal runs in total. The panel also
keeps one current mesh. This trades triangle uploads for reuse of the
stage pipeline. Measure those uploads before expanding to large bodies
of text. Consider a glyph atlas
and a shaping engine for paragraphs, bidirectional text or other scripts.

## What survives a restart

The Windows players read `%LOCALAPPDATA%\Taktvale\players\emberford.json`
for Emberford and `alder-reach.json` for Alder Reach. The 4 KiB limit covers bindings,
volume and preferences. A version 1 file keeps its volume and keyboard
mapping. An explicit save writes version 2. The files belong to the current Windows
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

The [shared menu](../viewer/src/player_services.rs) translates inputs before
the existing input handlers run. Each game lists its own actions and draws
the shared overlay in place of the regular HUD while settings are open. A replay records the resulting commands.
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
cargo test --locked --manifest-path rhi/windows/Cargo.toml --all-features
cargo test --locked --manifest-path tools/forest-shaders/Cargo.toml --lib dxc_reads_and_writes_beyond_max_path -- --ignored
cargo test --locked --manifest-path rhi/windows/Cargo.toml --features sound silent_pcm_reaches_the_device_and_drains -- --ignored
cargo test --locked --manifest-path rhi/d3d12/Cargo.toml --features stage warp_settlement_cutaway_keeps_the_target_and_measures_forward_metres -- --ignored
cargo test --locked --manifest-path viewer/bellback/Cargo.toml installed_fonts_cover_the_entire_catalog -- --ignored
cargo test --locked --manifest-path viewer/bellback/Cargo.toml window_round_trips_without_an_exclusive_mode -- --ignored
cargo test --locked --manifest-path viewer/bellback/Cargo.toml player_settings_readback -- --ignored
cargo test --locked --manifest-path viewer/alder-reach/Cargo.toml player_settings_readback -- --ignored
```

Point `TAKTVALE_DXC` at the installed x64 Windows SDK compiler. The DXC
check uses long file paths like those under a nested release target.
The compiler receives verbatim paths. The MSVC linker can still reject
a long library path. Use a short [managed build root or Cargo key](artifact-retention.md)
if linking fails with LNK1104 on an existing dependency at that limit.
Each filtered command must report one passed test. A zero-test exit
does not qualify the adapter. The endpoint check queues silence. A real listening test is separate.
Run the window test on a disposable Windows desktop. It opens a temporary
window, checks both sizes and verifies that changes wait while hidden.
Run the font test on an installation with coverage for all ten languages.
The two hardware D3D12 readbacks write 42 PNGs when
`TAKTVALE_SETTINGS_IMAGES` names a fresh directory. Check the English
rebinding capture and both tabs in all ten languages at maximum text
size for each player. The test uses 1280 by 800 and 1920 by 1080 and synthetic
button events. Also try `taktvale-alder --lean capture 0`
with a new output directory. An orbit view used to return the clear colour
behind the HUD. The settlement cutaway now measures forward distance
from world position and the camera matrix. Its WARP check compares the
foreground occluder, the retained target and depth at two distances under
one and four samples. The [project comparison](project-workflow.md)
exercises both players after packaging.

Before shipping, repeat focus, minimize, restore, monitor changes and
suspend on both Windows versions. Test unplugging an Xbox pad or a
DualSense during movement, reconnecting at rest, changing input, using two
pads in turn and quitting without a keyboard. Repeat with Steam Input on
and off, over USB and Bluetooth as applicable. Check actual prompts, a
saved rebinding and a clean offline restart. Verify the same replay after
each change. Review the translations with native speakers. Synthetic
reports, font checks and image readbacks alone do not qualify physical
controllers or a handheld.
