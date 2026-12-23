//! Resolve independent Cargo roots without compiling the products.
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeSet, env, path::Path, process::Command};

// Local source snapshots may have no usable Git directory. CI compares this
// inventory to the index, including additions and deletions in the merge.
const ROOTS: &[&str] = &[
    "action",
    "formats/encounter",
    "formats/expedition",
    "physics/compound",
    "rhi/d3d12",
    "tools/assets",
    "tools/check",
    "tools/collision-lab",
    "tools/forest-compat",
    "tools/forest-shaders",
    "tools/strikes",
    "viewer",
    "viewer/alder-reach",
    "viewer/bellback",
    "viewer/fir-creek",
    "viewer/mesh-codec",
    "viewer/ridgewater",
    "viewer/timber-crossing",
];

const VIA_CHECK: &[(&str, &str)] = &[
    ("host/history", "taktvale-history"),
    ("host/room", "taktvale-room"),
];

fn inventory(tracked: &str) -> Result<()> {
    let mut expected = BTreeSet::new();
    for root in ROOTS {
        expected.insert(format!("{root}/Cargo.toml"));
        expected.insert(format!("{root}/Cargo.lock"));
    }
    for (root, _) in VIA_CHECK {
        expected.insert(format!("{root}/Cargo.toml"));
    }
    let actual = tracked.split_terminator('\0').map(str::to_owned).collect();
    let diff: Vec<_> = expected.symmetric_difference(&actual).collect();
    ensure!(
        diff.is_empty(),
        "Tracked Cargo files disagree with tools/check/src/locks.rs: {diff:?}"
    );
    Ok(())
}

fn resolve(root: &Path, package: &str, frozen: bool) -> Result<()> {
    let manifest = format!("{package}/Cargo.toml");
    let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cargo.current_dir(root).args([
        "tree",
        if frozen { "--frozen" } else { "--locked" },
        "--depth",
        "0",
        "--manifest-path",
        &manifest,
    ]);
    if package == "tools/check" {
        cargo.args(["-p", "taktvale-check"]);
        for (_, library) in VIA_CHECK {
            cargo.args(["-p", library]);
        }
    }
    let output = cargo
        .output()
        .with_context(|| format!("Resolve {manifest}"))?;
    ensure!(
        output.status.success(),
        "{manifest} failed locked resolution ({}):\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

pub fn check(root: &Path, frozen: bool) -> Result<()> {
    let mut failures = Vec::new();
    for package in ROOTS {
        if let Err(error) = resolve(root, package, frozen) {
            failures.push(format!("{error:#}"));
        }
    }
    ensure!(failures.is_empty(), "{}", failures.join("\n"));
    println!(
        "Resolved {} independent lockfiles and {} libraries via tools/check",
        ROOTS.len(),
        VIA_CHECK.len()
    );
    Ok(())
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git").current_dir(root).args(args).output()?;
    ensure!(output.status.success(), "git {} failed", args[0]);
    Ok(String::from_utf8(output.stdout)?)
}

fn affects_locks(path: &str) -> bool {
    matches!(
        path.rsplit('/').next(),
        Some("Cargo.toml" | "Cargo.lock" | "rust-toolchain" | "rust-toolchain.toml")
    ) || path.split('/').any(|part| part == ".cargo")
        || path.starts_with("tools/check/")
        || matches!(
            path,
            "toolchain.lock" | "tools/check.sh" | ".github/workflows/ci.yml"
        )
}

pub fn ci(root: &Path) -> Result<()> {
    if env::var_os("GITHUB_ACTIONS").is_some() {
        inventory(&git(
            root,
            &[
                "ls-files",
                "-z",
                "--",
                ":(glob)**/Cargo.toml",
                ":(glob)**/Cargo.lock",
            ],
        )?)?;
        if env::var("GITHUB_EVENT_NAME").as_deref() == Ok("pull_request") {
            let paths = git(
                root,
                &[
                    "diff",
                    "--name-only",
                    "--no-renames",
                    "-z",
                    "HEAD^1",
                    "HEAD",
                    "--",
                ],
            )?;
            if !paths.split_terminator('\0').any(affects_locks) {
                println!("Cargo inventory matches. No lock inputs changed.");
                return Ok(());
            }
        }
    }
    check(root, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn inventory_requires_paired_roots_and_only_the_declared_libraries() {
        let mut tracked = String::new();
        for root in ROOTS {
            tracked.push_str(&format!("{root}/Cargo.toml\0{root}/Cargo.lock\0"));
        }
        tracked.push_str("host/history/Cargo.toml\0host/room/Cargo.toml\0");
        inventory(&tracked).unwrap();
        assert!(inventory(&tracked.replace("viewer/ridgewater/Cargo.lock\0", "")).is_err());
        assert!(inventory(&format!("{tracked}new/Cargo.toml\0new/Cargo.lock\0")).is_err());
        assert!(inventory(&format!("{tracked}host/room/Cargo.lock\0")).is_err());
    }

    #[test]
    fn select_nested_and_root_inputs() {
        for path in [
            "Cargo.toml",
            "action/Cargo.toml",
            "viewer/bellback/Cargo.lock",
            "nested/.cargo/config.toml",
            "toolchain.lock",
            "tools/check/src/locks.rs",
        ] {
            assert!(affects_locks(path), "{path}");
        }
        assert!(!affects_locks("docs/roadmap.md"));
        assert!(!affects_locks("viewer/src/main.rs"));
    }

    #[test]
    fn a_transitive_target_specific_change_invalidates_the_untouched_consumer() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for name in ["player", "shared", "physics"] {
            fs::create_dir_all(root.join(name).join("src"))?;
            fs::write(root.join(name).join("src/lib.rs"), "")?;
            fs::write(
                root.join(name).join("Cargo.toml"),
                format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2024'\n"),
            )?;
        }
        let player = root.join("player/Cargo.toml");
        let lock = root.join("player/Cargo.lock");
        let mut source = fs::read_to_string(&player)?;
        source.push_str("[dependencies]\nshared={path='../shared'}\n");
        fs::write(&player, source)?;
        assert!(resolve(root, "player", true).is_err());
        assert!(!lock.exists());
        let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let generate = || {
            Command::new(&cargo)
                .current_dir(root)
                .args([
                    "generate-lockfile",
                    "--offline",
                    "--manifest-path",
                    "player/Cargo.toml",
                ])
                .status()
        };
        ensure!(generate()?.success());
        resolve(root, "player", true)?;
        let before = fs::read(&lock)?;
        let shared = root.join("shared/Cargo.toml");
        let mut source = fs::read_to_string(&shared)?;
        source
            .push_str("[target.'cfg(windows)'.build-dependencies]\nphysics={path='../physics'}\n");
        fs::write(shared, source)?;
        for frozen in [false, true] {
            let error = resolve(root, "player", frozen).unwrap_err().to_string();
            assert!(
                error.contains("player/Cargo.toml") && error.contains("Cargo.lock"),
                "{error}"
            );
            assert_eq!(fs::read(&lock)?, before);
        }
        ensure!(generate()?.success());
        resolve(root, "player", true)
    }
}
