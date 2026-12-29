//! Build trusted Cargo inputs. Only one inspected executable is published.
use crate::{pack::path, read_bounded, store};
use anyhow::{Context, Result, ensure};
mod paths;
use object::{Architecture, File, Object, ObjectKind, ObjectSection};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(super) const LIMIT: usize = 256 << 20;
const NATIVE: &str = if cfg!(windows) { "pe64" } else { "elf64" };

pub(super) fn audit(bytes: &[u8], roots: &[String]) -> Result<&'static str> {
    let file = File::parse(bytes)?;
    ensure!(
        file.architecture() == Architecture::X86_64 && file.entry() != 0,
        "expected x86-64 player"
    );
    let target = match &file {
        File::Pe64(pe) if file.kind() == ObjectKind::Executable => {
            let header = &pe.nt_headers().file_header;
            ensure!(
                header.pointer_to_symbol_table.get(object::LittleEndian) == 0
                    && header.number_of_symbols.get(object::LittleEndian) == 0,
                "player contains COFF symbols"
            );
            if let Some(dir) = pe.data_directory(object::pe::IMAGE_DIRECTORY_ENTRY_DEBUG) {
                let data = dir.data(bytes, &pe.section_table())?;
                let entries =
                    object::pod::slice_from_all_bytes::<object::pe::ImageDebugDirectory>(data)
                        .map_err(|_| anyhow::anyhow!("invalid PE debug directory"))?;
                // MSVC keeps the linker section map even with /DEBUG:NONE.
                ensure!(
                    entries.iter().all(|e| matches!(
                        e.typ.get(object::LittleEndian),
                        object::pe::IMAGE_DEBUG_TYPE_POGO | object::pe::IMAGE_DEBUG_TYPE_REPRO | 20 // Extended DLL characteristics
                    )),
                    "player contains PE debugging information"
                );
            }
            "pe64"
        }
        File::Elf64(_) if matches!(file.kind(), ObjectKind::Executable | ObjectKind::Dynamic) => {
            "elf64"
        }
        _ => anyhow::bail!("expected an x86-64 Windows or Linux executable"),
    };
    ensure!(
        !file.has_debug_symbols() && file.symbols().next().is_none(),
        "player contains static symbols"
    );
    for section in file.sections() {
        let name = section.name()?;
        ensure!(
            !matches!(name, ".symtab" | ".strtab" | ".gdb_index" | ".rustc")
                && ![".debug", ".zdebug", ".stab", ".gnu_debug"]
                    .iter()
                    .any(|prefix| name.starts_with(prefix)),
            "player contains development sections"
        );
    }
    paths::audit(bytes, roots)?;
    Ok(target)
}

fn report(format: &str, bytes: &[u8], digest: blake3::Hash) -> Value {
    json!({
        "ok":true, "format":format, "file_bytes":bytes.len(),
        "source_markers":{
            "rust_suffixes":memchr::memmem::find_iter(bytes,b".rs").count(),
            "remap_prefixes":memchr::memmem::find_iter(bytes,b"@tv-").count()
        },
        "blake3_256":digest.to_hex().as_str()
    })
}

pub(super) const PATH_OVERLAP: usize = paths::COMMON_OVERLAP;

pub(super) fn check_data_paths(bytes: &[u8], first: bool) -> Result<()> {
    paths::audit_content(bytes, first)
}

pub(super) fn check(file: &Path) -> Result<Value> {
    let bytes = read_bounded(&path(file)?, LIMIT)?;
    Ok(report(audit(&bytes, &[])?, &bytes, blake3::hash(&bytes)))
}

pub(super) fn verify(file: fs::File, expected: blake3::Hash) -> Result<()> {
    let bytes = crate::read_file_bounded(file, LIMIT)?;
    ensure!(blake3::hash(&bytes) == expected, "player mismatch");
    ensure!(audit(&bytes, &[])? == NATIVE, "wrong player platform");
    Ok(())
}

type Remaps = BTreeMap<String, &'static str>;

fn remap(roots: &mut Remaps, path: &Path, alias: &'static str) -> Result<()> {
    if !path.is_absolute() || path.parent().is_none() {
        return Ok(());
    }
    for entry in [path, &canonical_root(path)?] {
        let raw = entry
            .to_str()
            .context("build paths must be UTF-8")?
            .trim_end_matches(std::path::is_separator);
        #[cfg(windows)]
        ensure!(
            matches!(entry.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_))),
            "expected a local build path"
        );
        let short = raw.strip_prefix(r"\\?\").unwrap_or(raw);
        let slash = short.replace('\\', "/");
        let native = slash.replace('/', std::path::MAIN_SEPARATOR_STR);
        for prefix in [raw, short, &slash, &native] {
            ensure!(!prefix.contains(['\x1f', '=']), "unsupported build path");
            roots.insert(prefix.to_string(), alias);
        }
    }
    Ok(())
}

fn canonical_root(target: &Path) -> Result<PathBuf> {
    let mut dir = target;
    while fs::symlink_metadata(dir).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        dir = dir.parent().context("invalid Cargo target directory")?;
    }
    let rest = target.strip_prefix(dir)?;
    ensure!(
        rest.components()
            .all(|p| matches!(p, std::path::Component::Normal(_))),
        "ambiguous build directory"
    );
    Ok(fs::canonicalize(dir)?.join(rest))
}

fn check_build_tree(output: &Path, target: &Path) -> Result<()> {
    let build = canonical_root(target)?;
    ensure!(
        !store::within(output, &build) && !store::within(&build, output),
        "separate the distribution and Cargo build directories"
    );
    Ok(())
}

fn build_flags() -> Result<Vec<String>> {
    if let Some(value) = env::var_os("CARGO_ENCODED_RUSTFLAGS") {
        let flags = value
            .to_str()
            .context("expected UTF-8 encoded Rust flags")?;
        return Ok(if flags.is_empty() {
            Vec::new()
        } else {
            flags.split('\x1f').map(String::from).collect()
        });
    }
    let value = env::var_os("RUSTFLAGS").unwrap_or_default();
    let flags = value.to_str().context("expected UTF-8 Rust flags")?;
    ensure!(!flags.contains('\x1f'), "invalid Rust flag separator");
    Ok(flags.split_whitespace().map(String::from).collect())
}

fn feature_args(features: &[String]) -> Result<Vec<&str>> {
    let mut seen = std::collections::BTreeSet::new();
    let mut args = Vec::new();
    ensure!(features.len() <= 16, "too many player features");
    for name in features {
        ensure!(
            (1..=64).contains(&name.len())
                && !name.starts_with('-')
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                && seen.insert(name),
            "invalid or duplicate player feature"
        );
        args.extend(["--features", name.as_str()]);
    }
    Ok(args)
}

fn reader_features(record: &Value, graph: &Value, target: &str) -> Option<bool> {
    if record["reason"] != "compiler-artifact" || record["target"]["name"] != "taktvale_pack" {
        return None;
    }
    // With --target, build dependencies are host artifacts. A host-only
    // compressor cannot read a release on the player's behalf.
    let directory = Path::new(target).join("release");
    if !record["filenames"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .any(|file| {
            let path = Path::new(file);
            path.extension().is_some_and(|ext| ext == "rlib")
                && ["build_directory", "target_directory"]
                    .iter()
                    .filter_map(|key| graph[*key].as_str())
                    .any(|root| {
                        path.strip_prefix(root)
                            .is_ok_and(|relative| relative.starts_with(&directory))
                    })
        })
        || !graph["packages"]
            .as_array()?
            .iter()
            .any(|p| p["id"] == record["package_id"] && p["name"] == "taktvale-pack")
    {
        return None;
    }
    let Some(features) = record["features"].as_array() else {
        return Some(false);
    };
    Some(
        ["compression", "protection"]
            .iter()
            .all(|feature| features.iter().any(|f| f == *feature)),
    )
}

#[derive(Clone, Copy, Default)]
pub(super) struct Options<'a> {
    pub paged: bool,
    pub omit_caller_locations: bool,
    pub symbols: Option<&'a Path>,
}

fn compile(
    manifest: &Path,
    bin: &str,
    features: &[String],
    output: &Path,
    options: Options<'_>,
) -> Result<(PathBuf, Vec<String>)> {
    let features = feature_args(features)?;
    let dir = manifest.parent().context("missing package directory")?;
    let mut paths = Vec::new();
    for name in [
        "CARGO_HOME",
        "RUSTUP_HOME",
        "CARGO_TARGET_DIR",
        "CARGO_BUILD_TARGET_DIR",
        "CARGO_BUILD_BUILD_DIR",
    ] {
        if let Some(value) = env::var_os(name).filter(|v| !v.is_empty()) {
            // Cargo expands build-dir templates relative to the workspace or its cache.
            if name == "CARGO_BUILD_BUILD_DIR" && value.to_string_lossy().contains('{') {
                continue;
            }
            let path = PathBuf::from(value);
            let absolute = if path.is_relative() {
                let absolute = std::path::absolute(path)?;
                // Preserve ordinary drive paths for native Windows build tools.
                #[cfg(not(windows))]
                let absolute = canonical_root(&absolute)?;
                absolute
            } else {
                path
            };
            paths.push((name, absolute));
        }
    }
    // Resolve the game's Cargo configuration and rustup overrides from its package.
    let cargo = || {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(dir)
            .env_remove("CARGO")
            .envs(paths.iter().map(|(name, path)| (*name, path)))
            .stdin(Stdio::null())
            .stderr(Stdio::inherit());
        cmd
    };
    let target = if cfg!(all(target_arch = "x86_64", windows, target_env = "msvc")) {
        "x86_64-pc-windows-msvc"
    } else if cfg!(all(
        target_arch = "x86_64",
        target_os = "linux",
        target_env = "gnu"
    )) {
        "x86_64-unknown-linux-gnu"
    } else {
        anyhow::bail!("build-player requires x86-64 Windows MSVC or Linux GNU")
    };
    let metadata = cargo()
        .args([
            "metadata",
            "--locked",
            "--format-version=1",
            "--filter-platform",
            target,
            "--manifest-path",
        ])
        .arg(manifest)
        .args(&features)
        .output()?;
    ensure!(metadata.status.success(), "cannot resolve release metadata");
    let graph: Value = serde_json::from_slice(&metadata.stdout)?;
    let mut flags = build_flags()?;
    let mut roots = Remaps::new();
    let mut cargo_home = None;
    if let Some(home) = env::home_dir() {
        remap(&mut roots, &home, "@tv-build")?;
        cargo_home = Some(home.join(".cargo"));
    }
    for (key, root) in &paths {
        match *key {
            "CARGO_HOME" => cargo_home = Some(root.clone()),
            "RUSTUP_HOME" => remap(&mut roots, root, "@tv-build")?,
            _ => (),
        }
    }
    if let Some(home) = cargo_home {
        remap(&mut roots, &home, "@tv-build")?;
        remap(&mut roots, &home.join("registry/src"), "@tv-deps")?;
        remap(&mut roots, &home.join("git/checkouts"), "@tv-deps")?;
    }
    for name in ["target_directory", "build_directory"] {
        if let Some(value) = graph[name].as_str() {
            let tree = Path::new(value);
            check_build_tree(output, tree)?;
            if let Some(root) = options.symbols {
                check_build_tree(root, tree)?;
            }
            remap(&mut roots, tree, "@tv-target")?;
        } else {
            ensure!(name != "target_directory", "missing Cargo target directory");
        }
    }
    remap(
        &mut roots,
        Path::new(
            graph["workspace_root"]
                .as_str()
                .context("missing workspace")?,
        ),
        "@tv-game",
    )?;
    let mut selected = None;
    for record in graph["packages"]
        .as_array()
        .context("missing Cargo packages")?
    {
        let file = Path::new(
            record["manifest_path"]
                .as_str()
                .context("missing package manifest")?,
        );
        let parent = file.parent().context("missing dependency path")?;
        if record["source"].is_null() {
            if fs::canonicalize(file)? == manifest {
                ensure!(selected.is_none(), "ambiguous player package");
                selected = record["id"].as_str();
            } else {
                remap(&mut roots, parent, "@tv-local")?;
            }
        } else if !parent
            .ancestors()
            .any(|p| p.to_str().and_then(|s| roots.get(s)) == Some(&"@tv-deps"))
        {
            // Directory replacements can live outside Cargo's own source cache.
            remap(&mut roots, parent, "@tv-deps")?;
        }
    }
    let selected = selected.context("expected a package manifest for the player")?;
    remap(&mut roots, dir, "@tv-game")?;
    // A strict prefix sorts before its longer matches. rustc uses the last match.
    for (prefix, alias) in &roots {
        flags.push(format!("--remap-path-prefix={prefix}={alias}"));
    }
    flags.push("-Cstrip=symbols".into());
    flags.push("-Cdebuginfo=0".into());
    if options.omit_caller_locations {
        flags.push("-Zlocation-detail=none".into());
    }
    #[cfg(all(windows, target_env = "msvc"))]
    flags.push("-Clink-arg=/DEBUG:NONE".into());
    let mut command = cargo();
    command
        .args([
            if options.symbols.is_some() {
                "rustc"
            } else {
                "build"
            },
            "--locked",
            "--release",
            "--message-format=json-render-diagnostics",
            "--manifest-path",
        ])
        .arg(manifest)
        .args(["--target", target, "--package", selected, "--bin", bin])
        .args(&features)
        .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
        .env("CARGO_PROFILE_RELEASE_STRIP", "symbols")
        .env("CARGO_PROFILE_RELEASE_DEBUG", "0")
        .env("CARGO_INCREMENTAL", "0");
    // Cargo caches the binary but does not track a map written by the
    // linker. Give each attempt its own argument, even on a retry.
    let pending = options.symbols.map(store::pending_path).transpose()?;
    if let (Some(root), Some(map)) = (options.symbols, &pending) {
        // Isolate the final executable from concurrent copies into the normal
        // Cargo target directory. Keep dependencies in the configured cache.
        let cache = graph["build_directory"]
            .as_str()
            .or_else(|| graph["target_directory"].as_str())
            .context("missing build directory")?;
        command
            .arg("--target-dir")
            .arg(root.join("link"))
            .env("CARGO_BUILD_BUILD_DIR", cache);
        command.arg("--").args(super::symbols::linker_args(map)?);
        // Check both native and canonical spellings in the image without
        // changing compiler flags for every dependency on each release.
        remap(&mut roots, root, "@tv-private")?;
    }
    let output = command.output()?;
    ensure!(output.status.success(), "release compilation failed");
    if let Some(map) = pending {
        super::symbols::collect(&map)?;
    }
    let mut exe = None;
    let mut reader = false;
    for line in output
        .stdout
        .split(|b| *b == b'\n')
        .filter(|s| !s.is_empty())
    {
        let record: Value = serde_json::from_slice(line)?;
        if options.paged
            && let Some(compatible) = reader_features(&record, &graph, target)
        {
            ensure!(
                compatible,
                "player pack reader lacks compression or protection"
            );
            reader = true;
        }
        if record["reason"] == "compiler-artifact"
            && record["target"]["name"] == bin
            && record["target"]["kind"] == json!(["bin"])
            && fs::canonicalize(
                record["manifest_path"]
                    .as_str()
                    .context("missing manifest")?,
            )? == manifest
        {
            ensure!(exe.is_none(), "ambiguous player output");
            exe = Some(PathBuf::from(
                record["executable"]
                    .as_str()
                    .context("missing executable")?,
            ));
        }
    }
    ensure!(!options.paged || reader, "missing paged player reader");
    Ok((
        exe.context("missing player artifact")?,
        roots.into_keys().collect(),
    ))
}

#[cfg(test)]
#[test]
fn reader_uses_target_artifacts_and_their_actual_features() {
    let graph = json!({
        "packages":[{"name":"taktvale-pack","id":"reader"}],
        "target_directory":"game/platform/target","build_directory":"other/cache"
    });
    let mut record = json!({
        "reason":"compiler-artifact","package_id":"reader",
        "target":{"name":"taktvale_pack"},
        "features":["protection","compression"],
        "filenames":["game/platform/target/release/deps/host.rlib"]
    });
    let check = |value: &Value| reader_features(value, &graph, "platform");
    assert_eq!(check(&record), None);
    record["filenames"] = json!(["other/cache/platform/release/build/pack/hash/out/file.rlib"]);
    assert_eq!(check(&record), Some(true));
    record["filenames"] = json!(["game/platform/target/platform/release/deps/file.rlib"]);
    assert_eq!(check(&record), Some(true));
    record["features"] = json!(["protection"]);
    assert_eq!(check(&record), Some(false));
    record["features"] = Value::Null;
    assert_eq!(check(&record), Some(false));
    record["package_id"] = json!("unrelated");
    assert_eq!(check(&record), None);
}

pub(super) fn build(
    manifest: &Path,
    bin: &str,
    output: &Path,
    omit_caller_locations: bool,
) -> Result<Value> {
    Ok(stage(
        manifest,
        bin,
        &[],
        output,
        None,
        Options {
            omit_caller_locations,
            ..Options::default()
        },
    )?
    .1)
}

pub(super) fn stage(
    manifest: &Path,
    bin: &str,
    features: &[String],
    output: &Path,
    package: Option<&Path>,
    options: Options<'_>,
) -> Result<(blake3::Hash, Value)> {
    let manifest = path(manifest)?;
    ensure!(
        manifest.file_name().is_some_and(|n| n == "Cargo.toml"),
        "expected Cargo.toml"
    );
    store::regular(&manifest)?;
    ensure!(
        !bin.is_empty() && !bin.starts_with('-'),
        "invalid binary name"
    );
    let output = path(output)?;
    let root = output.parent().context("expected output directory")?;
    store::new_destination(root, &output)?;
    let (player, roots) = compile(&manifest, bin, features, package.unwrap_or(root), options)?;
    let player = path(&player)?;
    let bytes = read_bounded(&player, LIMIT)?;
    if let Some(root) = options.symbols {
        let snapshot = store::directory(&root.join("link"))?;
        ensure!(
            snapshot.parent() == Some(root) && store::within(&player, &snapshot),
            "expected isolated linker output"
        );
        fs::remove_dir_all(snapshot)?;
    }
    let format = audit(&bytes, &roots)?;
    ensure!(format == NATIVE, "wrong player platform");
    let pin = blake3::hash(&bytes);
    let result = store::publish_new(root, &output, |staged| {
        staged.write_all(&bytes)?;
        staged.rewind()?;
        let mut verifier = blake3::Hasher::new();
        verifier.update_reader(Read::by_ref(staged).take(bytes.len() as u64 + 1))?;
        ensure!(verifier.finalize() == pin, "staged player changed");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            staged.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
        Ok((pin, report(format, &bytes, pin)))
    })?;
    Ok((pin, result))
}
