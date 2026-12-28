# Reproduce the evidence

Use the [registration](registration.md) and [briefs](briefs.md) for the original task conditions. The bundled evidence supports offline rechecks without an agent. These checks do not rerun or rescore the participants.

## Combat

Use two isolated copies of the registered action source, one clean and one with the single condition in the registration applied to `action/src/lib.rs`. Do this only in a disposable test copy. Use separate Cargo target directories. Reusing one output directory across worktrees can silently reuse the wrong executable. In preflight this produced identical binary hashes. We separated the builds and verified the clean and planted runs before registration.

Build with the [pinned toolchain](../action.md#run-and-inspect) on each target. From the repository root containing these examples, build the rechecker with:

```text
cargo +nightly-2026-08-15 build --locked --release --manifest-path action/Cargo.toml --example verify_trial
```

Use the absolute paths of trusted local binaries. The example is under `release/examples` in the Cargo target directory. In Bash, set `verify`, `clean` and `planted` to the rechecker, unmodified action executable and planted action executable respectively.

```bash
"$verify" docs/agent-trials/repair "$clean" "$planted"
"$verify" docs/agent-trials/edit "$clean"
```

The same positional arguments work on Windows. The [rechecker](../../action/examples/verify_trial.rs) reads the supplied directory and runs the specified executables there. It checks the retained JSON, replays the original and reduced cases on both implementations and replays both wind-up versions. The refusal files record observations during the edit. Use the [interactive integration tests](../../action/tests/cli/mcp.rs) to exercise a new conflict and stale undo from scratch. The rechecker cannot establish the order in which a participant performed actions or grade an explanation.

To repeat the regression checks, copy [held.rs](held.rs) and the three individual regression files in [repair](repair/) into `action/tests/` of each disposable source copy as separate Rust test files. Run the following in each copy with its own target directory.

```text
cargo +nightly-2026-08-15 test --locked --release --manifest-path action/Cargo.toml --no-fail-fast --test held --test fixc1 --test fixm2 --test fixm3
```

Expect four assertion failures on the planted copy and four passes on the clean one. Compiler failures are not successful negative controls. The held-out source is now public. Use new protected cases for a future qualifying round.

For the MCP workflow, build `--example trial_client` using the same command as for the rechecker. Copy it next to the chosen trusted `taktvale` executable in a new private directory. Supply the tool name and pipe a JSON argument object to the client. It negotiates one fresh stdio session, reads the requested result across pages, prints the structured result and exits. Inspect the returned API status even when the client process succeeds. A tool refusal is distinct from transport failure. The original trial client only handled single pages. The current client also accepts `tools/list` and follows [discovery cursors and result offsets](../project-operations.md#local-mcp) separately. Do not grant a write until the precise ID and payload have been reviewed.

## Room

Use the [checked Linux worker](../io-history.md) and the three [replay commands](../replay.md#try-successive-corrections). Compare the outputs with [original](room/original.txt), [first edit](room/first.txt) and [second edit](room/second.txt). The printed lines give events and the final state. Check the intervening state calculations against the [step rules](../../host/room/src/lib.rs) and the [replacement of provisional history](../../host/history/src/lib.rs).
