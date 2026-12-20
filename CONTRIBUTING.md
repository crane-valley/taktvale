# Contributing to Taktvale

Start with the [roadmap](docs/roadmap.md) and [language decisions](docs/languages.md). For a change to the wire format, determinism rules or proof assumptions, describe the intended behavior and compatibility impact before implementing it. Use [private reporting](SECURITY.md) for security issues.

## Develop a change

1. Create a topic branch from the latest `main`. Keep repository text, comments, commits and pull requests in English.
2. Follow the [Linux setup](docs/development.md#prepare-a-fresh-environment). Run `bash tools/check.sh quick` and the [suite covering your change](docs/development.md#verification-commands). Run `bash -n` on each changed shell script.
3. For simulation changes, add a reproducible input and expected outcome. Identify any changed theorem, assumption, negative control or byte-level contract. Distinguish proved properties from observed test results.
4. If dependencies change, review the lockfile and update the [third-party inventory](THIRD_PARTY_NOTICES.md). Keep original attribution and mark changes to adapted files.
5. Open a pull request against `main`. Include the commands you ran and any checks you could not run. Keep historical evidence tied to its recorded revision.

## License

Unless you explicitly state otherwise, contributions intentionally submitted for inclusion are licensed under the [Apache License 2.0](LICENSE), as described in section 5. Submit only material you have the right to contribute. Identify any third-party sources and their terms in the pull request.

## Developer Certificate of Origin

Read the [Developer Certificate of Origin 1.1](https://developercertificate.org/) before contributing. By adding your `Signed-off-by` trailer you certify that you have the right to submit the contribution under its stated license and accept the terms of the certificate. The record, including your sign-off, is public and may be retained indefinitely. Sign off only for yourself.

Use a name and email address you can publish. A GitHub-provided noreply address works when it matches your commit author email. For each commit you author, use the following command after reviewing the staged changes.

```bash
git commit -s -m "Describe the change"
```

Git appends a trailer such as `Signed-off-by: Alex Example <alex@example.org>`. The author and sign-off must match. If you forgot to sign your own most recent unpublished commit, review it and use `git commit --amend --no-edit -s`. Ask other authors to sign their own work. Never add someone else's sign-off. Cryptographic commit signing is a separate operation.

The requirement starts when this policy lands on `main`. The required CI check compares Git trailers to author identities on new non-merge commits, including documentation changes. A match alone cannot establish identity or ownership. Reviewers must check the origin of changes, including merge resolutions and any third-party material.
