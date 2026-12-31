mod products;
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeSet, env, path::Path, process::Command};

// Local source snapshots may have no usable Git directory. CI compares this
// inventory to the index, including additions and deletions in the merge.
const ROOTS: &[&str] = &[
    "action",
    "client",
    "formats/pack",
    "localization",
    "materials/procedural",
    "physics/compound",
    "render",
    "rhi/android",
    "rhi/d3d12",
    "rhi/vulkan",
    "rhi/windows",
    "shell",
    "tests/consumer",
    "tools/assets",
    "tools/check",
    "tools/conformance",
    "tools/hand",
    "tools/shaders",
    "viewer/alder-reach",
    "viewer/emberford",
    "viewer/player",
    "viewer/presentation",
];

const VIA_CHECK: &[(&str, &str)] = &[
    ("host/history", "taktvale-history"),
    ("host/room", "taktvale-room"),
];

const MEMBERS: &[&str] = &[
    "action/expedition",
    "action/host",
    "action/replay",
    "action/settlement",
    "action/space",
    "client/first",
    "render/frame",
    "render/gpu",
    "render/kit",
    "render/null",
];

fn inventory(tracked: &str) -> Result<()> {
    let mut expected = BTreeSet::new();
    for root in ROOTS {
        expected.insert(format!("{root}/Cargo.toml"));
        expected.insert(format!("{root}/Cargo.lock"));
    }
    for root in VIA_CHECK.iter().map(|(root, _)| root).chain(MEMBERS) {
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

#[derive(Debug, serde::Serialize)]
pub struct ProductionTree {
    root: String,
    target: &'static str,
    features: Vec<&'static str>,
    local_packages: Vec<String>,
}

pub fn dependencies(root: &Path) -> Result<Vec<ProductionTree>> {
    let mut trees = Vec::new();
    for package in ROOTS.iter().chain(MEMBERS) {
        if !products::policies(package).is_empty() {
            trees.extend(resolve(root, package, true)?);
        }
    }
    Ok(trees)
}

fn resolve(root: &Path, package: &str, frozen: bool) -> Result<Vec<ProductionTree>> {
    let manifest = format!("{package}/Cargo.toml");
    let tree = || {
        let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        cargo.current_dir(root).args([
            "tree",
            if frozen { "--frozen" } else { "--locked" },
            "--manifest-path",
            &manifest,
        ]);
        cargo
    };
    let mut trees = Vec::new();
    let policies = products::policies(package);
    if !policies.is_empty() {
        // The Linux job also resolves the Windows player, including target-only
        // edges. Conditional build tools still follow the actual build host.
        const WINDOWS: &str = "x86_64-pc-windows-msvc";
        let targets: &[&str] = if cfg!(target_os = "linux") {
            &["x86_64-unknown-linux-gnu", WINDOWS]
        } else {
            &[WINDOWS]
        };
        for (policy, &target) in policies
            .iter()
            .flat_map(|policy| targets.iter().map(move |target| (policy, target)))
        {
            let data = resolution(
                tree().args([
                    "--target",
                    target,
                    "--edges",
                    "normal,build",
                    "--prefix",
                    "none",
                    "--format",
                    "{p}\t{f}",
                    "--features",
                    &policy.features.join(","),
                ]),
                &manifest,
            )?;
            let local_packages = policy
                .validate(package, std::str::from_utf8(&data)?, target == WINDOWS)
                .with_context(|| format!("Check {manifest} for {target}"))?;
            trees.push(ProductionTree {
                root: package.to_owned(),
                target,
                features: policy.features.to_vec(),
                local_packages,
            });
        }
        return Ok(trees);
    }
    let mut cargo = tree();
    cargo.args(["--depth", "0"]);
    if package == "tools/check" {
        cargo.args(["-p", "taktvale-check"]);
        for (_, library) in VIA_CHECK {
            cargo.args(["-p", library]);
        }
    }
    resolution(&mut cargo, &manifest)?;
    Ok(trees)
}

fn resolution(cargo: &mut Command, manifest: &str) -> Result<Vec<u8>> {
    let output = cargo
        .output()
        .with_context(|| format!("Resolve {manifest}"))?;
    ensure!(
        output.status.success(),
        "{manifest} failed locked resolution ({}):\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output.stdout)
}

pub fn check(root: &Path, frozen: bool) -> Result<()> {
    let mut failures = Vec::new();
    let products = MEMBERS
        .iter()
        .filter(|package| !products::policies(package).is_empty());
    for package in ROOTS.iter().chain(products) {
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
    if env::var_os("GITHUB_ACTIONS").is_none() {
        return check(root, false);
    }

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
    let mut changes = None;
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
        changes = Some(paths);
    }
    let selection = products::Selection::for_changes(changes.as_deref());
    if selection.check_all() {
        check(root, false)?;
    } else {
        println!("Cargo inventory matches. No lock inputs changed.");
    }
    products::exercise(root, selection)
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
        for member in MEMBERS {
            tracked.push_str(&format!("{member}/Cargo.toml\0"));
        }
        inventory(&tracked).unwrap();
        assert!(inventory(&tracked.replace("viewer/alder-reach/Cargo.lock\0", "")).is_err());
        assert!(inventory(&format!("{tracked}new/Cargo.toml\0new/Cargo.lock\0")).is_err());
        assert!(inventory(&format!("{tracked}host/room/Cargo.lock\0")).is_err());
    }

    #[test]
    fn select_nested_and_root_inputs() {
        for path in [
            "Cargo.toml",
            "action/Cargo.toml",
            "viewer/alder-reach/Cargo.lock",
            "nested/.cargo/config.toml",
            "toolchain.lock",
            "tools/check/src/locks.rs",
        ] {
            assert!(affects_locks(path), "{path}");
        }
        assert!(!affects_locks("docs/roadmap.md"));
        assert!(!affects_locks("viewer/alder-reach/src/main.rs"));
    }

    #[test]
    fn a_locked_windows_only_path_dependency_cannot_bypass_the_check() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let package = "action/replay";
        for (dir, name) in [(package, "taktvale-replay"), ("other", "helper")] {
            fs::create_dir_all(root.join(dir).join("src"))?;
            fs::write(root.join(dir).join("src/lib.rs"), "")?;
            fs::write(
                root.join(dir).join("Cargo.toml"),
                format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2024'\n"),
            )?;
        }
        let manifest = root.join(package).join("Cargo.toml");
        let mut text = fs::read_to_string(&manifest)?;
        text.push_str("[target.'cfg(windows)'.dependencies]\nhelper={path='../../other'}\n");
        fs::write(&manifest, text)?;
        ensure!(
            Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
                .current_dir(root)
                .args(["generate-lockfile", "--offline", "--manifest-path"])
                .arg(&manifest)
                .status()?
                .success()
        );
        let error = resolve(root, package, true).unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.contains("x86_64-pc-windows-msvc") && message.contains("helper"),
            "{message}"
        );
        Ok(())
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
        resolve(root, "player", true)?;
        Ok(())
    }
}
