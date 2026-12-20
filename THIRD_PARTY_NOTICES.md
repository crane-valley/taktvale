# Third-party software

The [Apache License 2.0](LICENSE) covers original Taktvale work. Each dependency keeps its own terms. This inventory identifies sources for attribution. A binary distribution also needs the applicable license texts and notices for what it actually ships.

## Rattle and AnTT

[toolchain.lock](toolchain.lock) pins the [Rattle source tree](https://github.com/crane-valley/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56). Rattle is copyright 2026 Anthropic PBC. See the upstream [license](https://github.com/crane-valley/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/LICENSE) and [notice index](https://github.com/crane-valley/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/NOTICE) for the compiler, libraries, AnTT, x86 model and third-party ports.

The [test generator](tools/check/src/main.rs) adapts the upstream stream-copy example for a one-byte echo buffer. It marks the modified sources and copies the Rattle license and notice into the generated package. Preserve those files when redistributing the example. For a worker executable, check which library code is included and collect its applicable notices. The compiler and proof records are separate build inputs. Keep their accompanying licenses and notices with any redistributed copies.

## Rust packages

The [verification lockfile](tools/check/Cargo.lock) records exact versions and checksums, including optional and target-specific dependencies. The local history crate has no external dependencies at this revision. The table gives one available licensing choice per external package. Other choices remain available under the original terms.

| License choice | Packages |
| --- | --- |
| MIT | anyhow, bitflags, block-buffer, cfg-if, cpufeatures, crypto-common, digest, errno, fastrand, generic-array, getrandom, itoa, libc, linux-raw-sys, memchr, once_cell, proc-macro2, quote, r-efi, roxmltree, rustix, serde, serde_core, serde_derive, serde_json, sha2, syn, tempfile, typenum, version_check, windows-link, windows-sys, zmij |
| MIT AND Unicode-3.0 | unicode-ident |

When a lockfile or build target changes, inspect the resolved packages and their license files again. For each distributed build, include the applicable copyright and permission notices from the actual sources, including the Unicode data notice where applicable. Check the Rust runtime and any bundled native libraries separately.
