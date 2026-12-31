// Cargo resolves development tools into a lock even when a player omits them.
use anyhow::{Result, ensure};
use std::collections::BTreeSet;

pub(super) struct Policy {
    local: &'static [&'static str],
    windows: &'static [&'static str],
    player: bool,
}

const NATIVE: [&str; 9] = [
    "taktvale-client",
    "taktvale-d3d12",
    "taktvale-frame",
    "taktvale-gpu",
    "taktvale-kit",
    "taktvale-player",
    "taktvale-shell",
    "taktvale-view",
    "taktvale-windows",
];

pub(super) fn policy(dir: &str) -> Option<Policy> {
    let local: &'static [&str] = match dir {
        "action" => &["taktvale-action", "taktvale-compound"],
        "action/settlement" => &["taktvale-settlement-check"],
        "action/expedition" => &["taktvale-expedition-check", "taktvale-compound"],
        "action/observer" => &["taktvale-observer"],
        "action/replay" => &["taktvale-replay"],
        "formats/pack" => &["taktvale-pack"],
        "viewer/alder-reach" => &[
            "taktvale-alder",
            "taktvale-action",
            "taktvale-compound",
            "taktvale-localization",
            "taktvale-view",
        ],
        "viewer/emberford" => &["taktvale-emberford", "taktvale-localization"],
        "viewer/player" => &["taktvale-player", "taktvale-localization"],
        "viewer/presentation" => &["taktvale-view"],
        _ => return None,
    };
    Some(Policy {
        local,
        windows: match dir {
            "viewer/emberford" => &["taktvale-action", "taktvale-compound"],
            _ => &[],
        },
        player: matches!(
            dir,
            "viewer/alder-reach" | "viewer/emberford" | "viewer/player"
        ),
    })
}

impl Policy {
    pub(super) fn validate(&self, dir: &str, tree: &str, windows: bool) -> Result<Vec<String>> {
        let mut required: BTreeSet<_> = self.local.iter().copied().collect();
        if self.player && windows {
            required.extend(NATIVE);
            required.extend(self.windows);
            if cfg!(windows) {
                required.insert("taktvale-shaders");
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
                !matches!(name, "winit" | "wgpu" | "rustls" | "rcgen" | "aws-lc-rs")
                    && !name.starts_with("wgpu-")
                    && (self.player || !matches!(name, "cpal" | "rodio" | "egui" | "png")),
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

const SUITES: &[(&str, &[&str])] = &[
    (
        "localization",
        &[
            "viewer/player/src/",
            "viewer/alder-reach/src/client/camp/strings.tsv",
            "viewer/alder-reach/src/client/camp/dialogue.tsv",
        ],
    ),
    ("client", &["render/", "shell/"]),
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
    (
        "formats/pack",
        &[
            "action/examples/alder-reach.json",
            "viewer/alder-reach/scenes/alder-fair.json",
        ],
    ),
    ("tools/assets", &["formats/pack/", "action/Cargo.lock"]),
    ("viewer/presentation", &["action/src/space3/"]),
    (
        "viewer/alder-reach",
        &[
            "viewer/player/",
            "viewer/presentation/",
            "action/src/",
            "action/build.rs",
            "action/examples/",
            "action/package/",
            "localization/",
            "physics/compound/",
            "shell/",
        ],
    ),
    (
        "viewer/emberford",
        &["viewer/player/src/words.tsv", "localization/"],
    ),
    ("viewer/player", &["localization/"]),
];

fn selected(dir: &str, shared: &[&str], changes: &str) -> bool {
    changes.split_terminator('\0').any(|path| {
        path.strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
            || shared.iter().any(|prefix| path.starts_with(prefix))
    })
}

#[derive(Clone, Copy)]
pub(super) enum Selection<'a> {
    Full,
    Focused(&'a str),
}

impl<'a> Selection<'a> {
    pub fn for_changes(paths: Option<&'a str>) -> Self {
        match paths {
            Some(p) if !p.split_terminator('\0').any(super::affects_locks) => Self::Focused(p),
            _ => Self::Full,
        }
    }

    pub fn check_all(self) -> bool {
        !matches!(self, Self::Focused(_))
    }
}

pub(super) fn exercise(root: &std::path::Path, selection: Selection<'_>) -> Result<()> {
    use std::{env, process::Command};
    let target = env::var_os("CARGO_TARGET_DIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| root.join("action/target"), |dir| root.join(dir));
    let target = std::path::absolute(target)?;
    for &(dir, shared) in SUITES {
        if let Selection::Focused(paths) = selection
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
    fn a_lock_input_selects_every_suite() {
        for (paths, all) in [
            (None, true),
            (Some("viewer/alder-reach/Cargo.lock\0"), true),
            (Some("formats/pack/src/release.rs\0"), false),
            (Some("viewer/alder-reach/src/main.rs\0"), false),
        ] {
            assert_eq!(Selection::for_changes(paths).check_all(), all);
        }
    }

    #[test]
    fn source_tests_follow_shared_files_and_both_sides_of_a_rename() {
        let suites = |paths: &str| {
            SUITES
                .iter()
                .filter_map(|&(dir, shared)| selected(dir, shared, paths).then_some(dir))
                .collect::<Vec<_>>()
        };
        assert!(suites("docs/design.md\0viewer/presentation-old/src/lib.rs\0").is_empty());
        assert_eq!(suites("rhi/windows/src/lib.rs\0"), ["rhi/windows"]);
        assert_eq!(
            suites("render/gpu/src/lib.rs\0"),
            ["client", "render", "rhi/vulkan"]
        );
        assert_eq!(
            suites("shell/src/lib.rs\0"),
            [
                "client",
                "shell",
                "rhi/android",
                "rhi/windows",
                "viewer/alder-reach"
            ]
        );
        assert_eq!(
            suites("localization/src/lib.rs\0"),
            [
                "localization",
                "viewer/alder-reach",
                "viewer/emberford",
                "viewer/player"
            ]
        );
        assert_eq!(
            suites("formats/pack/src/lib.rs\0"),
            ["formats/pack", "tools/assets"]
        );
        assert_eq!(suites("tools/assets/src/pack.rs\0"), ["tools/assets"]);
        assert!(suites("action/Cargo.lock\0").contains(&"tools/assets"));
        assert!(suites("viewer/alder-reach/scenes/alder-fair.json\0").contains(&"formats/pack"));
        assert!(suites("action/examples/alder-reach.json\0").contains(&"formats/pack"));
        assert_eq!(
            suites("viewer/player/src/words.tsv\0"),
            [
                "localization",
                "viewer/alder-reach",
                "viewer/emberford",
                "viewer/player"
            ]
        );
        assert_eq!(
            suites("viewer/alder-reach/src/client/camp/dialogue.tsv\0"),
            ["localization", "viewer/alder-reach"]
        );
        assert_eq!(
            suites("materials/procedural/src/lib.rs\0"),
            ["materials/procedural"]
        );
        assert_eq!(
            suites("action/src/space3/units.rs\0"),
            [
                "action/settlement",
                "action/expedition",
                "action/observer",
                "viewer/presentation",
                "viewer/alder-reach"
            ]
        );
        assert_eq!(
            suites("action/tests/standalone/common.rs\0"),
            ["action/settlement", "action/expedition"]
        );
        assert_eq!(suites("action/examples/emberford.json\0").len(), 4);
        assert_eq!(
            suites("viewer/presentation/src/vector.rs\0"),
            ["viewer/presentation", "viewer/alder-reach"]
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
        let alder = format!(
            "taktvale-alder v1\ntaktvale-localization v1\ntaktvale-view v1\npng v1\n{action}"
        );
        for (root, tree, unrelated) in [
            ("action", action, "winit"),
            ("viewer/alder-reach", alder.as_str(), "taktvale-observer"),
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
    fn only_the_windows_players_link_the_native_renderer() {
        const RULES: [&str; 2] = ["taktvale-action", "taktvale-compound"];
        let words = "taktvale-localization v1\n";
        let row = |name: &str| format!("{name} v1\n");
        let rules = RULES.map(row).concat();
        for (dir, base, only) in [
            (
                "viewer/alder-reach",
                format!("taktvale-alder v1\ntaktvale-view v1\n{words}{rules}"),
                "",
            ),
            (
                "viewer/emberford",
                format!("taktvale-emberford v1\n{words}"),
                rules.as_str(),
            ),
            ("viewer/player", format!("taktvale-player v1\n{words}"), ""),
        ] {
            let rule = policy(dir).unwrap();
            let shaders = cfg!(windows).then_some("taktvale-shaders");
            let native: String = NATIVE.into_iter().chain(shaders).map(row).collect();
            let windows = format!("{base}{native}{only}");
            rule.validate(dir, &base, false).unwrap();
            rule.validate(dir, &windows, true).unwrap();
            assert!(rule.validate(dir, &base, true).is_err());
            assert!(rule.validate(dir, &windows, false).is_err());
            let missing = windows.replace("taktvale-shell v1\n", "");
            assert!(rule.validate(dir, &missing, true).is_err());
        }
    }
}
