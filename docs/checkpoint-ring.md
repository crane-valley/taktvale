# Fixed-size host checkpoints

Use the [checkpoint ring](../action/src/world/ring.rs) to keep the data file open between ticks. This opt-in layout avoids creating, reopening and renaming a file every step. It uses the same Rust admission, replay and [single-writer contract](world-recovery.md) as the default three-file layout.

## Try it

Run these commands in a checkout. Supply new directories for creation and measurement.

```sh
cd action
cargo run --release --locked --example world_lab -- create-ring trial-ring 17
cargo run --release --locked --example world_lab -- resume trial-ring 47
cargo run --release --locked --example measure_host -- trial-timing
```

Use `World::create_ring` for a new world. `World::create` still selects the three-file layout. Both use `World::resume` and require a trusted private directory. Keep all files together while closed. The generation record selects the layout. Old readers reject the new version. Opening an existing world never converts it.

## Storage and recovery

The host first publishes a 12,288-byte `world.ring`, then the 40-byte `session.id` with magic `TVE2`. Creation and session generation changes use temporary files, verification and rename. Each step writes one 180-byte record to offset 0, 4,096 or 8,192. A record contains `TVW1`, the little-endian writing generation, a 140-byte arena and a SHA-256 checksum of the preceding bytes. Unused records keep the same tag and checksum scheme with generation 1 and an all-zero arena payload. Those exact bytes are reserved and cannot encode a valid arena.

Repair damaged records first, fill unused positions next, then overwrite the oldest boundary. Flush and read back the record before returning a frame. Stop on failure. As with file replacement, an interrupted attempt can leave a complete new boundary even if the caller never received it. Reopen before retrying. A partial overwrite can invalidate the oldest backup. The last two complete records remain in their own positions once the ring is full.

Opening validates the directory layout, file size, checksums, session generations and distinct boundaries. Use `recover` for an explicit fallback after checksum damage. An unreadable file, unknown version, mixed layout or incorrect container length blocks recovery. The 4 KiB spacing makes no assumption about atomic writes, physical sectors or power-loss behavior. Damage to a single file can still affect all three records. Keep independent backups.

## Development measurements

The [measurement command](../action/examples/measure_host.rs) runs the file layout first and the ring second. It times input admission and synchronous publication of each of 2,048 steps. Four players alternate horizontal movement, each sending the same input 16 times per step. Each layout must accept 8,192 commands, suppress 24,576 repeats and rate-limit 98,304 deliveries. Compare every result with offline play and reopen the final world outside the timed sections. The output uses nanoseconds, nearest-rank percentiles and a count of durations longer than 1/60 second.

One release run on the same development PC gave the following milliseconds, rounded to three decimals. Linux ran under WSL on its native filesystem.

| Target | Layout | p50 | p95 | p99 | Maximum | Over budget |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Windows x64 | Files | 2.103 | 6.815 | 10.206 | 58.561 | 5 |
| Windows x64 | Ring | 0.196 | 0.243 | 0.312 | 0.711 | 0 |
| Linux x64 | Files | 1.378 | 1.720 | 2.334 | 11.185 | 0 |
| Linux x64 | Ring | 0.271 | 0.790 | 0.911 | 3.701 | 0 |

The four debug and release builds produced the same ring after the 17 + 47 example (SHA-256 `174767e2a3ea74165e1f5f1fa6c164092bd0e45fd703e3702576c0ea8a2365a7`). [Recovery tests](../action/src/world/tests.rs) cover a killed process with a partially overwritten slot and after a full publication, damage to two records, mixed layouts and truncation.

These timings exclude real-time pacing, network processing, rendering, other host workloads and combat. Storage caches, background activity, run order and hardware affect them. The [minimum host measurements](hosting.md#acceptance-gates) remain open.
