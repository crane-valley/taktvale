# Replay and provisional history

A Room worker accepts a stream of [version 1 frames](design.md#wire-format). Each request supplies its own map, state and 1–16 input bytes. A successful reply contains a 24-byte slot for every input in order, followed by zeros. A slot contains the next snapshot and the source tick's toggle and clear events. Invalid content takes precedence over tick exhaustion. Neither error returns a partial trace.

## Try successive corrections

Run `bash tools/room.sh` in the [pinned Linux environment](development.md) and set `worker` to the absolute path of the resulting executable. The following commands use the [stale-snapshot fixture](design.md#9-room-regression-tests).

```bash
bash tools/check.sh replay "$worker" --fixture
bash tools/check.sh replay "$worker" --fixture 3=10
bash tools/check.sh replay "$worker" --fixture 3=10 4=10
```

| Edits in order | Confirmed events | Final A and B x positions in pixels |
| --- | --- | --- |
| None | Toggle on at 3, clear at 4 | 46, 106 |
| Change tick 3 | Toggle on and clear at 4 | 44, 106 |
| Change ticks 3 and 4 | None | 42, 106 |

Replace `--fixture` with a path to an RD2L file. The reader accepts at most 1 MiB including the 223-byte header. It checks the version, terrain, initial snapshot, tick budget and exact length before starting a worker. Use a decimal source tick and two hexadecimal digits for the full replacement byte. The command confirms the prefix, replays the last 12 ticks or fewer, then applies edits in argument order. It changes only the in-memory copy. Events are printed after confirmation. Final coordinates use 1/256 pixel units.

## What is checked

**P4.** The [finite run](../formats/room_v1/frames/specs/Lib.antt) returns the final state and a list of every intermediate state and event pair. The [proof](../formats/room_v1/frames/proofs/Lib.antt) inducts over the shared prefix. The empty prefix preserves the suffix. The inductive case keeps the first slot and applies the law to the remaining prefix from its next state. The [read_request contract](../formats/room_v1/frames/src/lib.rt) uses the codec inverse to restore the boundary state. The suffix may contain any corrections. A fixed map, the same rules, a reached boundary snapshot and enough tick budget are required for the [replay interpretation](design.md#replay-law). A valid snapshot alone cannot establish reachability.

**Batch handling.** The checked status function validates the count, supplied padding, terrain and state and checks the whole tick budget before the first response byte. The [worker](../bin/worker/src/main.rt) selects the padding slice and calls the checked one-tick responder for each active slot. The host checks the complete 400-byte reply against a separate unit walk, including the ID, status, slot order, flags and zero fill. This comparison deliberately includes the cost of the reference model.

**P5 remains open.** The required invariant pairs every completed output frame with its request in order. With one request pending, any additional output must be a prefix of its unique reply. A partial request must produce no additional bytes. The pure proofs do not establish this relation for the entry point, the slicing and serialization loop or the operating system. The stream tests below are observations. No proof applies to the Rust process, and the [toolchain assumptions](probes.md#trust-boundary) still apply.

## Host behavior

The [history crate](../host/history/src/lib.rs) has no dependencies. One history instance owns one session. It holds a confirmed base plus up to 12 provisional entries. Each entry carries the original input byte, next snapshot and ordered events. Editing tick t starts from the retained state before t and replaces all entries from t onward only after the [Room adapter](../tools/check/src/room/replay.rs) validates the full reply. The cursor and confirmation boundary stay fixed during a correction. Confirmation drains events in order, so repeating it cannot publish a tick twice within that session.

The synchronous adapter owns one child and one outstanding request. Startup has a five-second deadline and warm exchanges have 250 ms. A failed exchange retires the child. The adapter retries once with the same proposal and a new generation and ID. A second failure pauses the history. The history API can resume or discard that proposal. The CLI reports the failure and exits. A well-formed logical error rejects the proposal immediately. This design does not guarantee delivery across a host crash.

## Reproduce the evidence

Use `bash tools/check.sh quick` for Rust checks and `bash tools/check.sh test-worker "$worker"` for executable tests. Use `bash tools/check.sh all` for two independent builds, proof settings, artifact comparisons and negative controls. The [run record](replay-results.json) includes the inputs, timings and binary hashes.

- Compare each of the 152 splits of lengths 1–16 with the unsplit trace and the independent model. Exercise all 272 combinations of length and remaining budget from 0 through 16 remaining ticks.
- Truncate a second frame at every internal byte boundary. Keep the first reply intact. Compare reused and fresh workers, interrupt a worker, and recover a paused proposal.
- Correct every supported depth in Room and a coordinate-free counter. Check stale tickets, partial confirmation, duplicate replies, final ticks and corruption at each reply byte.
- Reject a replay law that loses the prefix, a broken budget check and skipped padding validation in addition to the earlier controls.

## Additional local checks

These checks ran separately from the recorded suite. On the first clean worker, a temporary Rust harness split requests at all 245 internal boundaries and read replies one byte at a time. Each boundary exercised one 16-input batch, one invalid request and 16 individual steps. All 3,920 individual slots matched their batch counterparts across 4,410 exchanges.

A separate transport adapter dropped a completed reply, truncated one to 399 bytes, changed the magic, sent a stale ID and delayed startup beyond the deadline. Each case recovered with one fresh ID, the same payload and one set of events. A logical error produced no retry or events. A 25-input file accepted edits at 13 and 24, rejected 12 and 25 and retained its original file digest.

The earlier [Room record](room.md) tested a single-input worker. Two formerly invalid counts now succeed, and the current suite adds count 255. The 821 base cases and the additional replay checks are recorded separately.
