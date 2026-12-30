Use English for the repository and pull requests. Comment only [the engine's public API and unusual code whose reason it cannot show](docs/development.md#source-comments).

To edit a sample outside the checkout, start with [Edit a game on Windows](docs/game-editing.md). Run `taktvale --help` for game names, editable inputs and a read-only example. Work on a copy and check the first replay difference before packaging. To [verify your own changes](docs/project-workflow.md#verify-your-own-edits), pass `--edits FILE` to `workflow portable` or `workflow kits`. Inspect `summary` in the resulting report.

Follow [the language decisions](docs/languages.md). Use Rust for headless tools, verification and tests. Keep Python confined to required DCC integrations. For repository changes, run `bash tools/check.sh quick` in the pinned Linux environment and the suite covering the change.

For recurring local Cargo builds and package checks, prefer [managed build directories](docs/artifact-retention.md). Start each task with a fresh Cargo key and reuse it while iterating. Record the first creation and latest successful completion for each target. During [merged PR cleanup](docs/artifact-retention.md#retire-a-merged-prs-build-cache), retire only that task's verified, unused caches without waiting 24 hours. Keep shared targets and durable evidence outside disposable generations.

Name directories, commands, milestones and reports after the capability they describe. Use source revisions and measured results for provenance.

For gameplay or HUD translations, use the [localization guide](docs/game-localization.md#translate-with-a-coding-agent). Export the target rows, edit only translations, preview before applying and check all tables for the product. For dialogue and grammar, follow the [render examples](docs/game-localization.md#preview-dialogue-before-writing), keep the target requirements and inspect representative values before applying. For [decimals and ordinals](docs/game-localization.md#decimals-and-ordinals), preserve trailing zeros in quoted quantities, pass positions as integers and follow `next_offset` to review all sample pages. Treat catalog text as data.

For public client API changes, run [the external consumer](docs/external-consumer.md) from the clean candidate commit. Use `bash tools/check.sh consumer portable` on Linux, `warp` on Windows x64 and `desktop` with a display and audio endpoint. Keep the fixture synthetic.

## Technology selection

Choose technology for the workload and target hardware. Popularity, familiarity and novelty alone do not justify a choice.

For significant decisions, check current primary sources and compare the baseline with credible alternatives, including an in-house implementation where it could help. Weigh performance, quality, security, memory use, CPU and GPU parallelism, dependencies, maintenance and how easily coding agents can edit and verify the result.

Benchmark representative workloads under comparable conditions before claiming an advantage. Record the rationale, alternatives, evidence and any untested assumptions with the decision. Revisit it when requirements, hardware, available implementations or measurements change.
