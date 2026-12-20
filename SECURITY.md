# Security policy

Taktvale is experimental. The current development branch is `main`. There is no supported production release.

## Report a vulnerability

Use [private vulnerability reporting](https://github.com/crane-valley/taktvale/security/advisories/new) on GitHub. If the form is unavailable, open an issue asking for a private contact channel. Keep vulnerability details, affected data and reproduction steps out of the public issue.

In the private report, include the commit, platform, toolchain revision, impact and smallest safe reproducer you can provide. Remove credentials, personal information and unrelated data. For a proof discrepancy, identify the claim, input and observed result, and whether the run used prechecked library records.

## Trust boundaries

Treat build scripts, compiler inputs, executables and pull requests as untrusted until reviewed. Use an isolated environment without personal credentials or access to sensitive host files. A default WSL installation can access files on the Windows host.

The [verification workflow](docs/development.md#pull-request-checks) relies on a pinned compiler. Pull requests also trust the producer of the checked library records. The [replay evidence](docs/replay.md) describes which properties have proofs and which rely on tests. A passing check does not establish the safety of the entire host, toolchain or network stack.
