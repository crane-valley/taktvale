# Keep private player symbols

Turn on a linker map for a [packaged player](release-updates.md#publish)
when crash triage needs function addresses. The release still strips
static symbols, omits debug information and rejects embedded debug
references. The archive supports **function-level** lookup. It has no
line tables, inline stacks, source files or variable values.

## Build and retain

1. Prepare a private local parent with access restricted to trusted
   build and crash-analysis operators. On Windows verify its inherited
   permissions. Choose a fresh child for every attempt, outside the
   release, object store, assignment, previous installation and Cargo
   output. Keep it away from all store content, sync and log directories.
2. Set `symbol_archive` in the trusted package plan to that new absolute
   directory path. Omit the field for an ordinary build. Never share a
   plan containing private paths or pass a signing secret to a linker.
3. Run the existing `package-release` command. It reserves the private
   directory, generates a map only for the final binary, inspects the
   player and completes any [code signing](player-signing.md). On PE
   it requests a reproducible link to avoid time-only changes on
   relink. The normal signature checks require every byte outside the
   allowed signing fields to match the unsigned build. It binds
   `record.json` to the exact final image and `player.map`. Both files
   stay outside the installation, update and depot inputs.
4. Keep `symbols.record_blake3_256` from the successful build report
   in an independent trusted release ledger. Associate it with the
   game, target, revision and signed catalog. The digest in the
   private directory alone is insufficient to establish trust.
5. Preserve both private files for every supported or rollback build.
   Protect them as source material. A map can contain implementation
   names, object files and build paths. Restrict backups the same way.
   Never attach a map or a memory dump to a public issue.

A failed build attempts to discard both new directories. The map and
record are complete before the installation is finalized. There is no
single atomic commit across both outputs. After interruption or a missing
receipt, do not accept or reuse either new directory. Retain the old
archive, use new destinations and check the installation against the
trusted release policy. Switching map generation on or off can change the
PE file because only the map build passes `/Brepro`. Budget for a player
update and a new signature when changing this setting. Keep it consistent
across patch builds. Reuse of a signed player still
requires the [normal identity and signature checks](player-signing.md).

## Check and locate

Use the same release tool with `release` enabled. These commands take
no keys and do not launch the player. Use absolute paths for the image
and archive. Supply the digest from the trusted ledger.

```text
taktvale-assets check-symbols PLAYER ARCHIVE RECORD_DIGEST
taktvale-assets locate-symbol PLAYER ARCHIVE RECORD_DIGEST RVA_HEX
```

Check the installed image or the exact preserved copy first. The tool
checks the archive inventory and pinned record, recomputes the file
digests, validates the executable and requires supported code rows.
It matches the PE map's base, entry point and timestamp to the
executable. It matches the ELF code section addresses and lengths
and requires a symbol at the entry address.
The PE timestamp here identifies a build. Signature timestamp checks
remain separate.
Use the module that actually contained the faulting instruction.

- For PE64 subtract the module's loaded base from the program counter.
  The tool also subtracts the preferred base from linker addresses.
- For ELF64 subtract the load bias to get the link-time virtual address.
  For a fixed-address executable the bias can be zero.

Pass the resulting number as up to 16 hexadecimal digits without a
prefix. The result contains a one-based `match.line` in the private
map, a hexadecimal `symbol_rva` and a decimal byte `displacement`.
Read the name privately at that line. PE map rows lack a function size,
so `nearest_only` means the nearest preceding function in the same code
section. An address in alignment padding may have no reliable owner.
ELF lookup also checks the reported size. Folding and optimization can
make several names share an address. A missing match is an error.

## Check a panic trace

Feature `crash` of [`taktvale-windows`](../rhi/windows/src/crash.rs) writes
a text report on the PC of the player, on Windows x64. It shows no dialog
and sends nothing. The game decides where the files are and whether a player
is asked to send one. [ADR 0013](adr/0013-report-failures-as-text.md) has the
reasons.

```toml
[target.'cfg(windows)'.dependencies]
taktvale-windows = { path = "../engine/rhi/windows", features = ["crash"] }
```

Take it from the same checkout or revision as [the other engine crates](external-consumer.md#start-a-game-in-your-own-crate).
Call it once, early in `main`:

```rust
let about = concat!("My Game ", env!("CARGO_PKG_VERSION"));
if let Err(e) = taktvale_windows::crash::keep(&folder.join("crashes"), about) {
    eprintln!("no crash reports: {e}")
}
```

Set your own panic hook and exception filter before this call. Both still
run, after the report. One that is set later replaces the reports unless it
calls the one before it. An overlay or a driver can also replace the filter.

Every panic writes a file, also one that the game catches. A panic of the
game thread that ends `window::run` or `run` of the client is one file. An
exception that nothing handles writes a file too before the process ends.
The names have the time in UTC, such as `crash-20270101-123456-789.txt`, so
they sort by time. The call and each panic delete all but the newest eight.
Files with other names stay.

```text
My Game 1.2.0
Windows 10.0.26100
2027-01-01 12:34:56 UTC
exception c0000005 at my-game.exe 1a2b3c
read 0
stack
my-game.exe 1a2b3c
my-game.exe 19f07
KERNEL32.DLL 2e8d6
ntdll.dll 8c4fb
```

A panic has `panic in thread game at src\main.rs:12:5` and its text in place
of the lines on the exception. The first frames of its stack belong to the
report and to the Rust runtime. A build that [omits caller locations](release-protection.md#reduce-tracked-caller-information)
shows `<redacted>:0:0` there, and the stack still works.

Each frame is the file name of a module and an address relative to where
Windows loaded it, in hexadecimal digits. To find the function:

1. Match the first line of the report to a release, and take its image and
   its archive.
2. Take a frame with the name of the player. The tool has no map for a DLL.
3. Pass the address as it is to `locate-symbol`. Do not subtract a base.

```text
taktvale-assets locate-symbol PLAYER ARCHIVE RECORD_DIGEST 19f07
```

The first frame of an exception is the instruction that failed. Every other
frame is the last byte of a call that has not returned, so it lies in the
calling function even when that call is the last thing in it.

A report has no folders. A module is only a file name, and so is the source
file of a panic when the compiler stored its full path. The first line and
the text of a panic come from the game and stay as they are. Keep paths,
names and keys out of them.

Some ends leave no report or a short one:

- A stack overflow is reported on the thread that made the call and on
  threads that Rust started. Another thread needs its own
  [stack guarantee](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-setthreadstackguarantee).
- `abort` and the checks that end a process at once, such as the one for a
  damaged heap, skip the filter. A panic that aborts was reported before.
- A debugger gets the exception instead of the filter.
- A damaged stack ends the list of frames early. It has at most 64.

## Scope

The builder uses [Cargo's final compiler arguments](https://doc.rust-lang.org/cargo/commands/cargo-rustc.html)
for [a PE link map](https://learn.microsoft.com/en-us/cpp/build/reference/map-generate-mapfile)
or an [ELF link map](https://github.com/llvm/llvm-project/blob/main/lld/ELF/MapFile.cpp).
It accepts the native x86-64 linker layouts exercised by the pinned
builds. A different linker or map layout may be rejected. Each attempt
uses its own final output directory and reuses Cargo's configured
[intermediate build directory](https://doc.rust-lang.org/cargo/reference/build-cache.html).
Use one trusted writer for the workspace, cache and archive. Protect
the build cache and its logs like the archive. They may retain build
arguments, paths and a separate executable for every link attempt,
including retries. Keep the cache out of shared uploads. Use a dedicated
[managed Cargo generation](artifact-retention.md) for a release, rotate
it at a release boundary and review the retention plan. Do not delete
individual fingerprints or executables from an active cache.

The image
limit is 256 MiB and the map limit is 128 MiB. Archive files are
owner-only on Unix. The builder, linker and build directory must be
trusted throughout publication. Receipt checks detect swapped files
after publication. They do not attest to the compiler or collect crash
data.
