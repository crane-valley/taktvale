# Room viewer and acceptance

Moss Vault is a two-player local puzzle. Walk either character onto the gold seal, then move either character through the open gate. Entering the seal again toggles it off. A and B can share a tile.

![Moss Vault with two players, a seal and a closed gate](moss-vault.png)

## Start the viewer

Use the [pinned Linux toolchain](development.md) on x86-64 with an X11 display, Vulkan, a working keyboard layout and optional PulseAudio playback. On Ubuntu 24.04, the runtime packages include `libx11-6`, `libxi6`, `libxrandr2`, `libxcursor1`, `libxkbcommon-x11-0`, `libvulkan1`, a Vulkan driver such as `mesa-vulkan-drivers` and `pulseaudio-utils` for sound. WSLg provides the display and audio server. The Rust launcher uses the pinned Cargo environment and also searches `~/taktvale-phase1/viewer-runtime/usr` for user-local libraries and tools.

Run `bash tools/room.sh` from the worktree. Set `worker` to the absolute path of the resulting trusted executable in the printed evidence directory. For an all-suite run, use `run-1/worker`. Use only locally verified binaries and trusted local inputs.

```bash
bash tools/viewer.sh "$worker"
```

If you keep a verified copy at `~/taktvale-phase1/viewer-worker`, the argument is optional. Refresh that copy when changing the simulation. In PowerShell, [set `$Distro`](development.md#select-a-wsl-distribution-in-powershell) and run `wsl.exe -d $Distro -- bash tools/viewer.sh` from the worktree. The first build fetches graphics dependencies. The headless runner has a separate lockfile and no graphics dependencies.

| Key | Action |
| --- | --- |
| Space | Start or pause. Losing focus pauses live play. |
| W A S D / arrow keys | Move A / B. Hold both sets together to steer both characters. |
| N | Step with the held keys and retain up to 12 provisional ticks. |
| [ or ] | Select a provisional input. The left bar marks editable rows. |
| X | Replace the selected byte with both players' held directions. Release all directions to set zero. |
| Enter | Confirm the provisional window before returning to live play or replay. |
| R | Replay confirmed inputs from spawn. Compare the trace digest at the end. |
| F | Start a new Replay Lab session with the 12-tick fixture. |
| Y / U | Retry or discard a failed action after automatic recovery is exhausted. |
| M / Backspace / Esc | Toggle sound, reset to Moss Vault or quit. |

## Try a correction

Press F. Tick 3 is selected. Hold the left arrow alone and press X to change that input to `10` in hex. Press ] and repeat on tick 4. The first edit moves both events to tick 4. The second removes them. The amber row is selected. Coral marks changes to inputs, states or events since the last edit. The faint outlines on the board show the preceding result.

![Replay Lab after editing tick 3](replay-lab.png)

The [simulation thread](../viewer/src/player.rs) samples both players' held keys at 60 Hz, independently of drawing. Live ticks confirm immediately. Edits use the [same adapter](../host/room/src/lib.rs) as the headless checks. The adapter validates the entire reply against the independent unit-step model. Each confirmation updates the trace digest, records one input byte per tick and retains recent rows for display. A session stops at one million inputs. Replays are silent. Sound is best effort and only follows confirmation. Reset and Replay Lab start new sessions. The viewer does not save to disk. For RD2L files, use the [replay command](replay.md).

## Reproduce the checks

```bash
bash tools/check.sh quick
bash tools/check.sh all
bash tools/check.sh accept "$worker"
bash tools/viewer.sh "$worker" --check
bash tools/viewer.sh "$worker" --smoke
```

Run the latency test on an idle machine. `--check` runs without opening a window. `--smoke` opens a muted, automatically controlled window and measures 300 frames after a one-second warm-up. `--preview` writes two new PNG files in the current directory from the CPU canvas. It refuses to overwrite them. The [WGSL pass](../viewer/src/present.wgsl) maps this canvas to an sRGB surface with aspect-preserving scaling.

## Recorded run

The [machine-readable report](acceptance-results.json) identifies the implementation commit, worker, runner and viewer. Measurements used an i5-13500 under Ubuntu 24.04 on WSL 2 with the Windows High performance plan. The graphical run used software Vulkan through WSLg. This is one local research configuration.

- Two independent builds took 233.94 and 244.93 seconds. All 24 executable, theorem and verdict hashes and the proof settings matched. The 79 staged inputs came from the recorded commit. All 17 negative controls failed as expected.
- The [acceptance runner](../tools/check/src/accept.rs) checked 50,000 trajectory steps and 50,000 arbitrary valid states with a fixed seed. It also checked 454,656 legal cases around all 16 wall masks and 64 corner cases. Every reply matched all 400 expected bytes. Ten-input trajectory batches account for the difference between 554,720 transitions and 509,720 requests.
- The [viewer checks](../viewer/src/main.rs) solved Moss Vault in 116 ticks, replayed it and exercised 48 corrections across the low and high ends of the tick range. The same 600 inputs produced identical state and event hashes at simulated 30, 60 and 144 Hz display cadences.
- The final WSLg trial submitted 300 frames at 59.91 fps and ran the simulation at 60.06 Hz. The p99 interval between submissions was 21.047 ms. The p99 CPU draw and submission time was 4.990 ms. Presentation timestamps do not measure physical display refresh or input-to-photon latency.

### Latency

Each trial discards 512 warm-up requests and measures 10,000 more, from proposal through validation and history replacement. Single ticks also include confirmation. All six trials met their p99 budgets. Times below are microseconds.

| Workload | Trial | p50 | p95 | p99 | p99.9 | Max | p99 budget |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Advance one tick | 1 | 35 | 60 | 100 | 202 | 581 | 2,000 |
| Advance one tick | 2 | 34 | 46 | 89 | 151 | 475 | 2,000 |
| Advance one tick | 3 | 33 | 49 | 92 | 202 | 396 | 2,000 |
| Correct 12 ticks | 1 | 104 | 226 | 276 | 433 | 797 | 8,000 |
| Correct 12 ticks | 2 | 91 | 128 | 191 | 361 | 617 | 8,000 |
| Correct 12 ticks | 3 | 91 | 113 | 163 | 232 | 606 | 8,000 |

The first request with process startup took 343 µs. Recovery after terminating the worker took 296 µs. Peak reported RSS was 2,876 KiB for the headless host and 196 KiB for the worker. Each exchange carries 646 bytes on the pipes. This excludes internal copies and GPU transfers. The report includes host run-queue delay per trial, including warm-up.

### Faults and proof boundaries

The standard suite checks truncation, malformed content, stale tickets, worker termination, retries, confirmation and the [replay controls](replay.md). Separate local probes split requests at every internal byte boundary, compared 3,920 random batch slots against individual steps, and cut replies after each length from 0 through 399. A transport shim also dropped a completed reply, returned an old ID, corrupted the magic and delayed a reply beyond startup timeout. Recovery retained the payload and emitted the expected events once. Logical errors produced neither retry nor events. A silent PCM sink check and a note-order unit test covered sound. These additional probes are outside the recorded timing suite.

The [movement checks](movement.md) cover axis and paired motion. The Room worker links the [checked step and codec](room.md) and [P4 replay law](replay.md). The completion witness exercises a successful transition. The recorded viewer run predates the [P5 worker proof](io-history.md). The checks above provide observational evidence for the streaming entry point, host, rendering and sound. They do not prove I/O history, GPU correctness, deadlines, security or a portable release. The [existing trust assumptions](probes.md#trust-boundary) still apply.
