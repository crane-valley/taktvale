//! Enforce local package edges, including transitive build dependencies.
//! Cargo resolves development tools into a lock even when a player omits them.
use anyhow::{Result, ensure};
use std::collections::BTreeSet;

pub(super) struct Policy {
    local: &'static [&'static str],
    stage: bool,
    shell: bool,
}

pub(super) fn policy(dir: &str) -> Option<Policy> {
    let local: &'static [&str] = match dir {
        "action" => &["taktvale-action", "taktvale-compound"],
        "action/settlement" => &["taktvale-settlement-check"],
        "action/expedition" => &["taktvale-expedition-check", "taktvale-compound"],
        "action/observer" => &["taktvale-observer"],
        "action/replay" => &["taktvale-replay"],
        "formats/encounter-index" => &["taktvale-encounter-index"],
        "formats/pack" => &["taktvale-pack"],
        "formats/encounter" => &[
            "taktvale-encounter",
            "taktvale-encounter-index",
            "taktvale-action",
            "taktvale-compound",
        ],
        "formats/expedition" => &[
            "taktvale-expedition",
            "taktvale-encounter",
            "taktvale-encounter-index",
            "taktvale-action",
            "taktvale-compound",
        ],
        "viewer/alder-reach" => &[
            "taktvale-alder",
            "taktvale-action",
            "taktvale-compound",
            "taktvale-localization",
        ],
        "viewer/presentation" => &["taktvale-view"],
        "viewer/ridgewater" => &["taktvale-ridgewater", "taktvale-observer", "taktvale-view"],
        "viewer/bellback" => &[
            "taktvale-bellback",
            "taktvale-localization",
            "taktvale-view",
            "taktvale-action",
            "taktvale-compound",
            "taktvale-expedition",
            "taktvale-encounter",
            "taktvale-encounter-index",
        ],
        _ => return None,
    };
    Some(Policy {
        local,
        stage: matches!(
            dir,
            "viewer/ridgewater" | "viewer/bellback" | "viewer/alder-reach"
        ),
        shell: matches!(dir, "viewer/bellback" | "viewer/alder-reach"),
    })
}

impl Policy {
    pub(super) fn validate(&self, dir: &str, tree: &str, windows: bool) -> Result<Vec<String>> {
        let mut required: BTreeSet<_> = self.local.iter().copied().collect();
        if self.stage && windows {
            required.extend(["taktvale-d3d12", "taktvale-windows"]);
            if self.shell {
                required.insert("taktvale-shell");
            }
            if cfg!(windows) {
                required.insert("taktvale-forest-shaders");
            }
        }
        let mut actual = BTreeSet::new();
        for line in tree.lines() {
            let name = line.split_whitespace().next().unwrap_or_default();
            ensure!(!name.is_empty(), "Missing package in {dir} tree");
            // Path packages carry their location even with a different name.
            let local = line
                .split(" (")
                .skip(1)
                .any(|suffix| std::path::Path::new(suffix).is_absolute());
            if local || name.starts_with("taktvale-") {
                actual.insert(name);
            }
            ensure!(
                !matches!(name, "wgpu" | "rustls" | "rcgen" | "aws-lc-rs")
                    && !name.starts_with("wgpu-")
                    && (self.stage || !matches!(name, "winit" | "cpal" | "rodio" | "egui" | "png")),
                "Unexpected {name} in {dir} production dependencies"
            );
        }
        let missing: Vec<_> = required.difference(&actual).collect();
        let extra: Vec<_> = actual.difference(&required).collect();
        ensure!(
            missing.is_empty() && extra.is_empty(),
            "{dir} production packages differ. Missing {missing:?}, unexpected {extra:?}"
        );
        Ok(actual.into_iter().map(str::to_owned).collect())
    }
}

// Keep source-sharing roots in the existing Linux job. Use the action
// target for common dependencies, even when a change needs only one test.
const SUITES: &[(&str, &[&str])] = &[
    (
        "localization",
        &[
            "viewer/src/player_services/common.tsv",
            "viewer/src/expedition/camp/strings.tsv",
            "viewer/src/expedition/camp/dialogue.tsv",
            "viewer/bellback/src/hud/strings.tsv",
            "viewer/bellback/src/hud/story.tsv",
            "viewer/bellback/src/hud/dialogue.tsv",
        ],
    ),
    ("materials/procedural", &[]),
    ("render", &[]),
    ("shell", &[]),
    ("rhi/android", &["shell/"]),
    (
        "rhi/vulkan",
        &["render/", "tools/conformance/", "tools/hand/"],
    ),
    ("rhi/windows", &["shell/"]),
    (
        "action/settlement",
        &[
            "action/src/",
            "action/examples/",
            "action/tests/standalone/",
        ],
    ),
    (
        "action/expedition",
        &[
            "action/src/",
            "action/examples/",
            "action/tests/standalone/",
            "physics/compound/",
        ],
    ),
    ("action/observer", &["action/src/", "action/examples/"]),
    ("formats/encounter-index", &["formats/encounter/"]),
    (
        "formats/pack",
        &[
            "action/examples/timber-crossing.json",
            "viewer/timber-crossing/scene.json",
        ],
    ),
    (
        "tools/assets",
        &[
            "formats/pack/",
            "tools/forest-shaders/Cargo.lock",
            "viewer/mesh-codec/Cargo.lock",
            "action/Cargo.lock",
        ],
    ),
    (
        "formats/encounter",
        &[
            "formats/encounter-index/",
            "action/src/",
            "action/build.rs",
            "action/examples/",
            "physics/compound/",
        ],
    ),
    (
        "viewer/presentation",
        &["viewer/src/", "viewer/art/", "action/src/space3/"],
    ),
];

fn selected(dir: &str, shared: &[&str], changes: &str) -> bool {
    changes.split_terminator('\0').any(|path| {
        path.strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
            || shared.iter().any(|prefix| path.starts_with(prefix))
    })
}

// Releasing the real player invokes an optimized native build. A refresh of
// unrelated lockfiles still checks all dependency trees without paying for it.
fn delivery(paths: &str) -> bool {
    selected(
        "tools/assets",
        &[
            "formats/pack/",
            "viewer/timber-crossing/",
            "viewer/src/parts.rs",
            "viewer/src/capture_set.rs",
            "viewer/src/rig_data.rs",
            "viewer/src/vector.rs",
            "viewer/art/crossing.tvr",
            "viewer/src/expedition/shapes.rs",
            "viewer/src/expedition/shell/ticks.rs",
            "materials/procedural/Cargo.toml",
            "rhi/d3d12/Cargo.toml",
            "rhi/windows/Cargo.toml",
            "shell/Cargo.toml",
            "tools/forest-shaders/Cargo.toml",
            "action/src/",
            "action/build.rs",
            "action/examples/",
            "action/Cargo.",
            "physics/compound/",
            ".cargo/",
            "toolchain.lock",
            "tools/check/src/locks",
            ".github/workflows/ci.yml",
            "THIRD_PARTY_NOTICES.md",
        ],
        paths,
    )
}

#[derive(Clone, Copy)]
pub(super) enum Selection<'a> {
    Full,
    LockInputs(&'a str),
    Focused(&'a str),
}

impl<'a> Selection<'a> {
    pub fn for_changes(paths: Option<&'a str>) -> Self {
        match paths {
            None => Self::Full,
            Some(p) if p.split_terminator('\0').any(super::affects_locks) => Self::LockInputs(p),
            Some(p) => Self::Focused(p),
        }
    }

    pub fn check_all(self) -> bool {
        !matches!(self, Self::Focused(_))
    }

    fn release(self) -> bool {
        match self {
            Self::Full => true,
            Self::LockInputs(paths) | Self::Focused(paths) => delivery(paths),
        }
    }
}

fn rehearse(root: &std::path::Path, target: &std::path::Path) -> Result<()> {
    use std::{env, process::Command};
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let game = "viewer/timber-crossing/Cargo.toml";
    let run = |args: &[&str]| {
        let mut cmd = Command::new(&cargo);
        cmd.current_dir(root)
            .env("CARGO_TARGET_DIR", target)
            .args(args);
        cmd
    };
    let fetched = run(&[
        "fetch",
        "--locked",
        "--target",
        "x86_64-unknown-linux-gnu",
        "--manifest-path",
        game,
    ])
    .status()?;
    ensure!(
        fetched.success(),
        "Cannot fetch the release player dependencies"
    );
    let game_test = run(&[
        "test",
        "--frozen",
        "--manifest-path",
        game,
        "--features",
        "protected-player",
        "--lib",
        "--test",
        "project",
    ])
    .status()?;
    ensure!(game_test.success(), "Player or editing tests failed");
    let result = run(&[
        "test",
        "--locked",
        "--manifest-path",
        "tools/assets/Cargo.toml",
        "--features",
        "release",
        "--test",
        "release",
        "--",
        "--ignored",
        "--exact",
        "package::crossing::portable",
    ])
    .stderr(std::process::Stdio::inherit())
    .output()?;
    let report = String::from_utf8_lossy(&result.stdout);
    print!("{report}");
    ensure!(
        result.status.success() && report.contains("test result: ok. 1 passed;"),
        "Expected one successful protected player rehearsal"
    );
    Ok(())
}

pub(super) fn exercise(root: &std::path::Path, selection: Selection<'_>) -> Result<()> {
    use std::{env, process::Command};
    let target = env::var_os("CARGO_TARGET_DIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| root.join("action/target"), |dir| root.join(dir));
    let target = std::path::absolute(target)?;
    let release = cfg!(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu"
    )) && selection.release();
    for &(dir, shared) in SUITES {
        let player = dir == "tools/assets" && release;
        if let Selection::Focused(paths) = selection
            && !player
            && !selected(dir, shared, paths)
        {
            continue;
        }
        println!("Checking {dir}");
        let run = |action: &str, options: &[&str]| -> Result<()> {
            let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
            let status = cargo
                .current_dir(root)
                .args([
                    action,
                    "--locked",
                    "--manifest-path",
                    &format!("{dir}/Cargo.toml"),
                ])
                .env("CARGO_TARGET_DIR", &target)
                .args(options)
                .status()?;
            ensure!(
                status.success(),
                "Cargo {action} {dir} {options:?} failed with {status}"
            );
            Ok(())
        };
        match dir {
            "localization" | "viewer/presentation" => run("test", &["--all-features"])?,
            "formats/pack" => {
                run("test", &[])?;
                run(
                    "check",
                    &["--no-default-features", "--features", "protection"],
                )?;
                run("test", &["--all-features"])?;
            }
            "tools/assets" => {
                run("test", &[])?;
                run("test", &["--all-features", "--lib", "--test", "release"])?;
                if player {
                    rehearse(root, &target)?;
                }
            }
            _ => run("test", &[])?,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_and_lock_runs_choose_the_player_separately() {
        for (paths, all, player) in [
            (None, true, true),
            (Some("viewer/bellback/Cargo.lock\0"), true, false),
            (Some("viewer/timber-crossing/Cargo.toml\0"), true, true),
            (Some("formats/pack/src/release.rs\0"), false, true),
            (Some("viewer/bellback/src/main.rs\0"), false, false),
        ] {
            let selection = Selection::for_changes(paths);
            assert_eq!((selection.check_all(), selection.release()), (all, player));
        }
    }

    #[test]
    fn release_follows_package_inputs_even_when_other_suites_are_skipped() {
        for name in [
            "tools/assets/src/release.rs",
            "formats/pack/src/release/catalog.rs",
            "viewer/timber-crossing/src/protected.rs",
            "action/examples/timber-crossing.json",
            "action/src/crossing/replay/take.rs",
            "action/src/navigation.rs",
            "viewer/src/parts.rs",
            "viewer/src/capture_set.rs",
            "viewer/art/crossing.tvr",
            "viewer/src/expedition/shapes.rs",
            "viewer/src/expedition/shell/ticks.rs",
            "viewer/timber-crossing/tests/project.rs",
            "materials/procedural/Cargo.toml",
            "rhi/d3d12/Cargo.toml",
            "rhi/windows/Cargo.toml",
            "shell/Cargo.toml",
            "tools/forest-shaders/Cargo.toml",
            "action/src/party.rs",
            "THIRD_PARTY_NOTICES.md",
        ] {
            assert!(delivery(&format!("old.rs\0{name}\0")), "{name}");
            assert!(delivery(&format!("{name}\0new.rs\0")), "{name}");
        }
        assert!(!delivery(
            "docs/design.md\0viewer/bellback/Cargo.lock\0action/tests/cli.rs\0"
        ));
    }

    #[test]
    fn source_tests_follow_shared_files_and_both_sides_of_a_rename() {
        let suites = |paths| {
            SUITES
                .iter()
                .filter_map(|&(dir, shared)| selected(dir, shared, paths).then_some(dir))
                .collect::<Vec<_>>()
        };
        assert!(suites("docs/design.md\0viewer/presentation-old/src/lib.rs\0").is_empty());
        assert_eq!(suites("rhi/windows/src/lib.rs\0"), ["rhi/windows"]);
        assert_eq!(suites("render/gpu/src/lib.rs\0"), ["render", "rhi/vulkan"]);
        assert_eq!(
            suites("shell/src/lib.rs\0"),
            ["shell", "rhi/android", "rhi/windows"]
        );
        assert_eq!(suites("localization/src/lib.rs\0"), ["localization"]);
        assert_eq!(
            suites("formats/pack/src/lib.rs\0"),
            ["formats/pack", "tools/assets"]
        );
        assert_eq!(suites("tools/assets/src/pack.rs\0"), ["tools/assets"]);
        assert!(suites("action/Cargo.lock\0").contains(&"tools/assets"));
        assert!(suites("viewer/mesh-codec/Cargo.lock\0").contains(&"tools/assets"));
        assert!(suites("viewer/timber-crossing/scene.json\0").contains(&"formats/pack"));
        assert!(suites("action/examples/timber-crossing.json\0").contains(&"formats/pack"));
        for path in [
            "viewer/src/expedition/camp/dialogue.tsv\0",
            "viewer/bellback/src/hud/dialogue.tsv\0",
        ] {
            assert!(suites(path).contains(&"localization"));
        }
        assert_eq!(
            suites("viewer/bellback/src/hud/story.tsv\0"),
            ["localization"]
        );
        assert_eq!(
            suites("viewer/src/player_services/common.tsv\0"),
            ["localization", "viewer/presentation"]
        );
        assert_eq!(
            suites("materials/procedural/src/lib.rs\0"),
            ["materials/procedural"]
        );
        assert_eq!(suites("action/src/space3/units.rs\0").len(), 5);
        for path in [
            "action/build.rs",
            "action/examples/bellback.json",
            "action/src/lib.rs",
            "action/src/space3.rs",
        ] {
            assert!(suites(path).contains(&"formats/encounter"), "{path}");
        }
        assert_eq!(
            suites("action/tests/standalone/common.rs\0"),
            ["action/settlement", "action/expedition"]
        );
        assert_eq!(suites("action/examples/emberford.json\0").len(), 4);
        assert_eq!(
            suites("formats/encounter-index/src/lib.rs\0viewer/src/vector.rs\0"),
            [
                "formats/encounter-index",
                "formats/encounter",
                "viewer/presentation"
            ]
        );
    }

    #[test]
    fn checks_both_sides_of_the_boundary() {
        let dir = "action/expedition";
        let rule = policy(dir).unwrap();
        let base = "taktvale-expedition-check v0.1.0 (path)\ntaktvale-compound v0.1.0 (path)\nserde v1.0.0\n";
        let check = |tree: &str| rule.validate(dir, tree, false);
        assert_eq!(
            check(base).unwrap(),
            ["taktvale-compound", "taktvale-expedition-check"]
        );
        check(&format!(
            "{base}serde v1.0.0 (*)\nserde_derive v1.0.0 (proc-macro)\nsyn v1.0.0 (proc-macro) (*)"
        ))
        .unwrap();
        let path = std::env::current_dir().unwrap();
        assert!(
            check(&format!(
                "{base}other v1.0.0 (proc-macro) ({})",
                path.display()
            ))
            .is_err()
        );
        assert!(check("taktvale-expedition-check v0.1.0").is_err());
        for extra in ["taktvale-action", "taktvale-view", "winit", "wgpu-core"] {
            assert!(check(&format!("{base}{extra} v1.0.0 (*)")).is_err());
        }
    }

    #[test]
    fn a_workflow_edit_cannot_mix_the_display_and_game_dependencies() {
        let action = "taktvale-action v1\ntaktvale-compound v1\n";
        let alder = format!("taktvale-alder v1\ntaktvale-localization v1\npng v1\n{action}");
        let journey = format!(
            "taktvale-expedition v1\ntaktvale-encounter v1\ntaktvale-encounter-index v1\n{action}"
        );
        for (root, tree, unrelated) in [
            ("action", action, "winit"),
            ("formats/expedition", journey.as_str(), "taktvale-alder"),
            ("viewer/alder-reach", alder.as_str(), "taktvale-expedition"),
        ] {
            let policy = policy(root).unwrap();
            policy.validate(root, tree, false).unwrap();
            for optional in ["rustls", "rcgen", "aws-lc-rs"] {
                assert!(
                    policy
                        .validate(root, &format!("{tree}{optional} v1\n"), false)
                        .is_err()
                );
            }
            assert!(
                policy
                    .validate(root, &format!("{tree}{unrelated} v1\n"), false)
                    .is_err()
            );
            assert!(
                policy
                    .validate(root, &tree.replace("taktvale-compound v1\n", ""), false)
                    .is_err()
            );
        }
    }

    #[test]
    fn only_localized_players_need_the_catalog_compiler() {
        for dir in super::super::ROOTS {
            if let Some(policy) = policy(dir) {
                assert_eq!(
                    policy.local.contains(&"taktvale-localization"),
                    matches!(*dir, "viewer/alder-reach" | "viewer/bellback"),
                    "{dir}"
                );
            }
        }
    }

    #[test]
    fn observer_player_cannot_link_the_encounter_or_hunt() {
        let dir = "viewer/ridgewater";
        let rule = policy(dir).unwrap();
        let base = "taktvale-ridgewater v1\ntaktvale-view v1\ntaktvale-observer v1\n";
        let mut windows = format!("{base}taktvale-d3d12 v1\ntaktvale-windows v1\n");
        if cfg!(windows) {
            windows.push_str("taktvale-forest-shaders v1\n");
        }
        assert!(rule.validate(dir, base, true).is_err());
        let missing = windows.replace("taktvale-windows v1\n", "");
        assert!(rule.validate(dir, &missing, true).is_err());
        assert!(rule.validate(dir, &windows, false).is_err());
        for (tree, native) in [(base, false), (windows.as_str(), true)] {
            rule.validate(dir, tree, native).unwrap();
            for other in [
                "taktvale-action",
                "taktvale-bellback",
                "taktvale-expedition",
                "taktvale-encounter",
                "taktvale-compound",
            ] {
                assert!(
                    rule.validate(dir, &format!("{tree}{other} v1"), native)
                        .is_err()
                );
            }
        }
    }
}
