# Room worker I/O history (P5)

The [worker](../bin/worker/src/main.rt) checks the [version 1 protocol](design.md#wire-format) at its entry point. The claim concerns bytes actually transferred on Linux x86-64. After each modeled call, completed replies match complete requests in order. A write in progress may have sent only a prefix of the next reply. A partial request cannot contribute any output.

For example, suppose the worker has read one complete request and 15 bytes of the next header. Its output must be exactly the first reply. Once the second request is complete, the worker can write its reply. If the next write fails after 17 bytes have already been sent, those 17 bytes must be the second reply's header and first payload byte. They cannot be a repeated part of the first reply.

## Statement and proof

[The specification](../bin/worker/specs/Lib.antt) defines the relation on input and output byte strings. `History` starts empty. Each extension appends one `Pair` to the previous streams. A pair requires a framed 246-byte request and the corresponding 400-byte reply. The decision checks the padding after the supplied count and gives invalid content priority over tick exhaustion. The reply echoes the ID. Success applies the [Room step](../games/room/rules/specs/Lib.antt) in input order, encoding the next state and both events at each tick. Errors carry no active slots. Zero fill occupies the rest of the payload.

| Point in the program | Required relation |
| --- | --- |
| Before reading a new header | `Ready` holds for the whole stream. Every request has its complete reply. |
| After a read on descriptor 0 | `Reading` allows at most 246 additional input bytes and keeps the previous output unchanged. Each next read must fit in the remaining space. |
| After a write on descriptor 1 | `Pending` exhibits the previous history, one complete request and the split of its exact reply into sent and remaining bytes. The sent part may be empty or complete. |
| Exit with status 0 | `Clean` requires a complete history and a final zero-byte result from a nonempty read on descriptor 0. |

The [event lemmas](../bin/worker/proofs/Events.antt) use the count returned by each call. A short read preserves the filled prefix of the mutable slice. A short write consumes exactly the transferred prefix. A failed transfer adds no bytes. The [input proof](../bin/worker/proofs/History.antt) joins the four fields using the header and snapshot codec inverses. The [reply proof](../bin/worker/proofs/Answer.antt) advances through the header, slots and padding. Only a completed reply restores the [loop invariant](../bin/worker/proofs/Invariants.antt).

[The implementation proof](../bin/worker/proofs/Lib.antt) connects these facts to `fill`, `send`, the reply functions and the service loop. The [entry point check](../bin/worker/proofs/Guarantee.antt) fixes the generated `main` contract, including its per-call invariant, successful exit condition and no-panic mark. The invariant applies even if a later call fails or the program never returns. A malformed header, truncated body or failed write need not leave a complete history.

## Scope

The proof relies on the [pinned toolchain and execution model](probes.md#trust-boundary). It covers safety of the worker's modeled transfers. It gives no guarantee of progress, scheduling, response time, delivery to the reader, host retry behavior or correctness of the operating system. EOF here means a zero return from the modeled read. The proof does not establish why the external stream ended. The Rust host, viewer, network and other architectures remain outside the claim.

## Reproduce

Use the [Linux environment](development.md) and run `bash tools/check.sh all`. The runner checks each executable against its verdict, compares two independent builds and inspects dependency settings. The [negative controls](../tools/check/src/audit.rs) include restarting a short read or write at offset zero, exchanging the halves of the request ID and dropping EOF from the successful exit condition. Each change must fail in the corresponding proof.

```bash
# Set worker to the absolute path of run-1/worker in the printed evidence directory.
bash tools/check.sh test-worker "$worker"
bash tools/check.sh accept "$worker"
bash tools/viewer.sh "$worker" --check
```

## Recorded run

The [machine-readable evidence](io-history-results.json) records commit `cdeb0a78bb4d3f63c0945ab1f638382113261de2` and the pinned compiler. All 86 input digests matched that commit. The two build commands took 225.55 and 226.10 seconds. All 24 artifacts matched across builds. The worker and its verdict both had SHA-256 `3a318b9b4bb101f77b67e593a6465be2a58034e7a377ee15e54c866a15817b21`. All 21 negative controls were rejected. The weakened step control targets the frames library directly so the worker's independent use of the same contract cannot mask the original diagnostic.

The application targets used proofs on build, no additional axioms, no unproved application modules and no foreign shims. The worker requested neither O3 nor whole-program optimization. The latter flag controls optimization independently of checking the executable. The dependency report lists 12 unproved declarations across the pinned core, allocation and standard libraries. These declarations remain part of the [trust review](probes.md#trust-boundary).

Each build passed 821 worker cases, 245 truncated second requests, 152 batch splits and 272 tick-budget combinations. The acceptance runner compared 509,720 replies against the independent model. The input and reply digests match the [earlier acceptance run](acceptance-results.json). The three measured p99 times were 53, 57 and 53 µs for one tick and 117, 120 and 120 µs for a 12-tick correction. These are local observations under WSL 2. The viewer check produced identical traces at 30, 60 and 144 Hz, replayed no effects and solved the room in 116 ticks.

### Additional local fault checks

These checks were separate from the recorded suite. A temporary Rust harness split input at all 245 internal request boundaries, with 4,410 exchanges and 3,920 matching single-step and batch slots. Reading one byte at a time on the host does not force a short write in the worker.

To exercise actual short writes, a separate Linux probe redirected stdout to a fresh regular file with `SIGXFSZ` ignored. It used `prlimit --fsize=N:N` with each limit from 400 through 799 bytes on a two-request stream, once with a successful batch first and once with a content error first. Each of the 800 runs exited with status 1 and wrote exactly the first N bytes of the unlimited output. A closed input descriptor and output to `/dev/full` also returned status 1. A host adapter separately exercised lost, truncated, stale, corrupted and timed-out replies. Each triggered a single retry with a fresh ID and unchanged payload. A logical rejection triggered no retry.
