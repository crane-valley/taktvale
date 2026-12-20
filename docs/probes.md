# Toolchain and executable probes

This experiment checks whether the pinned toolchain can produce executable evidence for a movement rule and live pipe I/O. It covers three small programs. This checkpoint covers only these probes. See the [Room checks](room.md) for the current worker.

## Reproduce

After the [environment setup](development.md), [set `$Distro`](development.md#select-a-wsl-distribution-in-powershell) in PowerShell and run the following from the Taktvale worktree.

```powershell
wsl.exe -d $Distro -- bash tools/phase1.sh probes
```

Keep the source and toolchain unchanged while this runs. [The runner](../tools/check/src/main.rs) prints the evidence directory under `~/taktvale-phase1/probes-*`. It snapshots the experiment and creates two independent Bazel workspaces on the Linux filesystem. Both use the same bootstrapped compiler, pinned toolchain tree and downloaded dependencies. They start with separate output trees, ignore user configuration and disable disk and remote action caches. The wrapper checks the compiler against stage 5. These are two cold builds of the programs, with no second compiler bootstrap.

Each run saves the build log, rule XML, dependency report, generated sources, and the executable, theorem and verdict for each program. The runner compares each executable with its own verdict before executing the archived copy. It checks that the dependency settings and executable hashes agree between runs. Only a successful run writes `passed.json`. Keep the whole directory for review. The build outputs and local paths stay outside the repository.

## Claims and tests

- **Stream copy** builds the pinned `@rattle//tests/programs/cat:cat` target directly. Both stream programs must copy empty input and an 8,450-byte binary stream exactly.
- **Motion** checks a [total function](../tests/axis_bounds/src/main.rt) against a [relation over mathematical integers](../tests/axis_bounds/specs/Lib.antt). Given a legal signed 32-bit X coordinate from 0 through 63,488 and two buttons, the output stays legal. Equal buttons preserve X. A single direction moves 512 units or stops at the corresponding edge. The executable checks ten concrete outcomes, including a move from the spawn X, a reversal, opposing buttons, and both sides of the clamping thresholds. There are no internal walls or Y motion in this experiment.
- **Echo** uses a [one-byte specialization](../tools/check/src/main.rs) of the pinned stream-copy example. The generator adapts the buffer bound in the implementation, specification and proofs, changes the crate name, and proves the initial singleton length by reflexivity. The generated copy retains its license and notices. The I/O invariant limits the outstanding input to one byte and requires output to be a prefix of input. A successful return requires EOF and exact correspondence. Status 1 identifies a failed transfer. Blocking and response time remain outside the proof.
- **Live pipe** sends all 256 byte values in order. [The host test](../tools/check/src/io.rs) waits for each matching reply before writing the next byte, keeps stdin open until the last reply, checks for trailing output, and tests invalid read and write directions separately. The five-second timeout is a test guard. This does not exercise multi-byte frame fragmentation.
- **Negative controls** independently inject a false claim that every result is zero and change a rightward step to 511. Each must fail in the expected postcondition of `horizontal`. A build that fails for an unrelated reason fails the experiment. Only the second run's temporary copy is edited and the original is restored.

## Trust boundary

The comparison depends on the specifications, source-to-MIR translation, program logic, standard library contracts, proof checker and its caches, verdict driver, compiler bootstrap, linked runtime libraries, build tools and hashes. The backend statement uses models of x86-64 and Linux. It is conditional on those models and their execution assumptions. The bootstrap compiler itself has no verdict. This experiment does not independently recheck the backend proof.

The I/O specifications describe system calls. Use a supported processor, a compatible kernel, open descriptors 0–2, ordinary pipes, sufficient resources and no debugger, process interference or syscall filters affecting the runtime. The proof does not guarantee delivery to a remote peer, fairness, bounded memory or latency. A resource failure can abort a checked executable. The host harness, shell, OS and WSL configuration remain trusted. The WSL instance can access host files. Only run trusted research inputs here.

Review `rattle/docs/THREAT_MODEL.md`, `rattle/docs/THREAT_MODEL_DETAILS.md` and `rattle/library/core/README.md` in the pinned source before interpreting a verdict. A library can declare unproved modules. A program reaching an unproved runtime function cannot rely on a library build as evidence. Inspect the final verdict and the dependency report together. Do not extend a probe verdict to the future worker.

## First run on the pinned toolchain

[The recorded results](probes-results.json) bind the compiler, input files and all nine artifacts to their SHA-256 hashes. The runner measured 198.30 and 204.89 seconds for the two build commands. All three executables, their verdicts and theorem files matched byte for byte across runs. The two dependency reports also matched. The motion witnesses, empty and binary streams, 256 live exchanges and both error paths passed in each run. The false claim failed at `horizontal/impossible` and the changed implementation failed at `horizontal/exact`.

All three binaries used the verdict path with proofs enabled, no additional axioms or foreign shims, and no O3 or whole-program optimization request. The optimization flag is distinct from the whole-executable verdict. None of the three declared unproved modules. Their library graph includes 12 unproved module declarations across core, alloc and std, excluding duplicate test declarations. The report lists them individually. A declaration alone does not show that the executable calls the module. No blanket claim about the standard library follows from these builds.

The next checkpoint adds one internal wall and tests 1,000 exchanges with fragmented reads and writes before relying on a resident worker.
