# Third-party software

The [Apache License 2.0](LICENSE) covers original Taktvale work. Each dependency keeps its own terms. This inventory identifies sources for attribution. A binary distribution also needs the applicable license texts and notices for what it actually ships.

## Rattle and AnTT

[toolchain.lock](toolchain.lock) pins the [Rattle source tree](https://github.com/crane-valley/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56). Rattle is copyright 2026 Anthropic PBC. See the upstream [license](https://github.com/crane-valley/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/LICENSE) and [notice index](https://github.com/crane-valley/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/NOTICE) for the compiler, libraries, AnTT, x86 model and third-party ports.

The [test generator](tools/check/src/main.rs) adapts the upstream stream-copy example for a one-byte echo buffer. It marks the modified sources and copies the Rattle license and notice into the generated package. Preserve those files when redistributing the example. For a worker executable, check which library code is included and collect its applicable notices. The compiler and proof records are separate build inputs. Keep their accompanying licenses and notices with any redistributed copies.

The [worker proofs](bin/worker/proofs) adapt the [stream-copy proof](https://github.com/crane-valley/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/tests/programs/cat/proofs) for framed Room exchanges, short transfers and the worker entry point. The adapted files carry the upstream copyright and Apache-2.0 identifier.

## Rust packages

Each independent Cargo root has a lockfile that identifies exact package versions and checksums.

- Rules and formats include [action](action/Cargo.lock), [settlement check](action/settlement/Cargo.lock), [expedition check](action/expedition/Cargo.lock), [observer](action/observer/Cargo.lock), [compound collision](physics/compound/Cargo.lock), [replay checker](action/replay/Cargo.lock), [cooked pack](formats/pack/Cargo.lock) and [procedural materials](materials/procedural/Cargo.lock).
- Development tools include [localization](localization/Cargo.lock), [verification](tools/check/Cargo.lock), [external consumer](tests/consumer/Cargo.lock), [local assets](tools/assets/Cargo.lock), [backend conformance](tools/conformance/Cargo.lock), [test window control](tools/hand/Cargo.lock), [portable shaders](tools/shaders/Cargo.lock) and [stage shaders](tools/forest-shaders/Cargo.lock).
- Rendering and players include the [game client](client/Cargo.lock), [rendering layers](render/Cargo.lock), [platform shell](shell/Cargo.lock), [D3D12](rhi/d3d12/Cargo.lock), [Vulkan](rhi/vulkan/Cargo.lock), [Windows platform](rhi/windows/Cargo.lock), [Android platform](rhi/android/Cargo.lock), [shared presentation](viewer/presentation/Cargo.lock) and [Alder Reach](viewer/alder-reach/Cargo.lock).

Together these lockfiles contain 239 distinct external package versions, counting optional and platform-specific dependencies once per version. The action CLI uses the same SHA-256 implementation as the verification tools and uses libc constants on Unix to open recorded cases. The following table gives one licensing choice available under each package's declared terms. Where multiple options exist, the original choices remain available.

| License choice | Packages in the lockfiles |
| --- | --- |
| Apache-2.0 | blake3, constant_time_eq, unicode-linebreak, winit |
| Apache-2.0 AND MIT | dpi |
| MIT AND Unicode-3.0 | unicode-ident |
| ISC | libloading, rustls-webpki, untrusted |
| Apache-2.0 AND ISC | aws-lc-rs, ring |
| Apache-2.0 AND ISC AND MIT AND BSD-3-Clause | aws-lc-sys |
| Zlib | zlib-rs |
| BSD-3-Clause | subtle, zstd-safe |
| BSD-3-Clause AND BSD-2-Clause | zstd-sys |
| MIT | All other external packages in these lockfiles |

The optional [online rooms](docs/online-play.md) use rustls and rcgen with AWS-LC. For a distribution with `online-play`, include the notices for the selected crates and the bundled native code. Inspect `LICENSE` in aws-lc-rs 1.20.0 and aws-lc-sys 0.48.0, including `aws-lc/LICENSE` in the latter. The action lockfile and Cargo metadata also list ring. The `taktvale-party` release build graphs on Windows and Linux select only the AWS-LC provider.

The [protected pack](docs/release-protection.md), [release key tool](docs/release-keys.md) and the external test client use ring 0.17.14 for Ed25519, HKDF and ChaCha20-Poly1305. Keep its `LICENSE`, `LICENSE-BoringSSL` and `LICENSE-other-bits` with the applicable notices for the target. Use the MIT option for zeroize 1.9.2, memchr 2.8.4 and object 0.39.1. The player inspector uses object and memchr. The final package audit also uses memchr.

The [paged pack reader and writer](docs/pack-compression.md) use zstd-safe
8.4.0 and zstd-sys 2.2.0 with bundled
[Zstandard 1.6.0](https://github.com/facebook/zstd/tree/v1.6.0). Include the wrapper license files and both bundled
BSD license texts with distributed binaries. The offline format comparison
uses miniz_oxide 0.9.1 and adler2 2.0.1 under the MIT option.

The [Windows platform](rhi/windows/Cargo.toml) uses the windows 0.58 bindings. The optional shader build and the stage pipeline cache use blake3 1.8.9 and constant_time_eq 0.6.2 under the Apache-2.0 option. DXC and its companion libraries come from the operator's installed SDK. The application embeds the compiled shaders.

The [Vulkan backend](rhi/vulkan/Cargo.toml) uses ash 0.38.0 under its MIT option and libloading. The validation layers and the shader compiler that writes SPIR-V come from the operator's installed Vulkan SDK.

The dialogue layout feature uses unicode-linebreak 0.1.5 and unicode-segmentation 1.14.0. The offline preview uses unicode-width 0.2.3. Font files are not included in the repository or the kit.

When a lockfile or build target changes, inspect the resolved packages and their license files again. For each distributed build, include the applicable copyright and permission notices from the actual sources, including the Unicode data notice where applicable. Check the Rust runtime and any bundled native libraries separately.

### Native play kit

The [local kit](docs/alder-player.md#make-a-kit) records its target-specific inventory and actual choices in `kit.json`. It copies the top-level notices and license files available in the resolved crates, plus the toolchain's library copyright report and license directory. The [builder](viewer/alder-reach/examples/playkit/notices.rs) lists the packages whose registry copy omits a license text and the choice it makes for them.
