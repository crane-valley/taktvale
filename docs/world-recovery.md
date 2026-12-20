# Recovering a local action host

The [world library](../action/src/world.rs) adds single-writer storage to the Rust session. Use the [source example](../action/examples/world_lab.rs) in a private scratch directory to reproduce a restart. The last argument is a count of new ticks, from 0 to 256. Choose a new directory name for a new world.

```sh
cd action
cargo run --locked --example world_lab -- create trial 17
cargo run --locked --example world_lab -- resume trial 47
cargo run --locked --example world_lab -- create uninterrupted 64
```

Compare the second and third JSON results. Both end at boundary 64 with identical `state` bytes. The resumed run starts at 17 with a higher `generation`. Concatenate the first two `events` arrays to compare all 64 ticks. Each inner array holds that tick's ordered events. The example drives two players against one enemy using the absolute tick. Each step also runs the accepted player actions through an offline arena for comparison.

For a new world, use `create-ring` to try the [fixed-size alternative](checkpoint-ring.md). The following file publication steps describe the default layout.

## Host contract

Use a dedicated local directory owned by the host. Only one cooperating writer may open it. Do not expose these paths or lifecycle calls to untrusted clients or MCP requests.

1. Create a fresh directory or lock an existing world. An OS file lock on `writer.lock` lasts for the lifetime of the host. On resume, verify the stored generation and select the newest valid state. Reserve a strictly newer session generation before returning. Even a zero-step resume changes the generation.
2. Bind players to the new session outside the simulation. Discard open inputs and connection state from the previous session. A queue receipt alone does not commit gameplay. Old-session deliveries receive `StaleSession`.
3. Advance the Rust session and write one full checkpoint per tick. Reuse an empty or damaged slot first, then the oldest boundary. Keep up to two prior valid snapshots. The checkpoint covers the entire committed prefix, leaving no additional log tail to replay. It cannot reproduce historical notifications.
4. Write a same-directory temporary file, flush and close it, read it back, compare the bytes, and rename it over the destination. Flush directory metadata on Unix. Return a frame only after publication succeeds. Stop admission and reopen on error. A failure after rename may have published the step. Check the recovered boundary before retrying.
5. A partial or complete `pending.tmp` is never a recovery source. Missing or checksum-damaged slots require explicit fallback via `recover DIRECTORY TICKS`. This may roll back gameplay. Inspect a closed copy first. The `damaged` count describes the slots at open. New steps replace bad slots. Unknown versions, invalid generation records, conflicting boundaries, unreadable files and worlds without a valid snapshot fail closed.

## Files

| Name | Bytes | Contents |
| --- | ---: | --- |
| `session.id` | 40 | `TVE1`, session generation, checksum |
| `a.save`, `b.save`, `c.save` | 180 | `TVW1`, writing session generation, [140-byte arena](saves.md), checksum |
| Unused slot | 40 | `TVP1`, generation 1, checksum |

Each generation is a little-endian unsigned 32-bit integer. Exhaustion stops the host. SHA-256 covers all preceding bytes of each record. The checksum detects accidental damage. It provides no authentication. The generation counter is independent of the three rotating snapshots so recovering an older boundary does not reuse a previously issued session number within the same world.

## Evidence and limits

The [tests](../action/src/world/tests.rs) passed in debug and release on Windows and Linux x64. They killed a child process with a partial temporary file, with a complete unpublished file and after publication. Each restart rejected the previous session, released the dead writer's lock and matched offline play through seven more steps. The tests also cover non-ASCII paths, overlapping writers, failed writes, recovery after losing two slots, version mismatch and counter exhaustion.

The three rotating files matched across all four builds after the 17 + 47 exercise. With both release builds closed between steps, copying the entire test directory in either direction at boundary 17 produced identical resume JSON (SHA-256 `29de9c0aeb8b35b60cfcf79c3bc5b242ac2c3315a0304858d09020390d1c2caf`). The combined event stream and final arena matched the uninterrupted run.

The fixture covers local process loss. Power-loss guarantees, full disks, network filesystems, directory tampering, backups restored over a live world, version migration, export conflicts, persistent operation IDs and exactly-once notification delivery remain open. Windows does not flush directory metadata in this implementation. Measure the cost of synchronous publication on the target host before using this design at 60 Hz. See the [hosting gates](hosting.md#acceptance-gates).
