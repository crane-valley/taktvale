// Cargo resolves development tools into a lock even when a player omits them.
use anyhow::{Result, ensure};
use std::collections::BTreeSet;

pub(super) struct Policy {
    local: &'static [&'static str],
    windows: &'static [&'static str],
    pub(super) features: &'static [&'static str],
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

const ONLINE: &[&str] = &["online-play"];

pub(super) fn policies(dir: &str) -> Vec<Policy> {
    let local: &'static [&str] = match dir {
        "action" => &[
            "taktvale-action",
            "taktvale-compound",
            "taktvale-expedition",
            "taktvale-host",
            "taktvale-replay",
            "taktvale-settlement",
            "taktvale-space",
        ],
        "action/expedition" => &[
            "taktvale-compound",
            "taktvale-expedition",
            "taktvale-replay",
            "taktvale-space",
        ],
        "action/host" => &["taktvale-host"],
        "action/replay" => &["taktvale-replay"],
        "action/settlement" => &["taktvale-replay", "taktvale-settlement"],
        "action/space" => &["taktvale-space"],
        "formats/pack" => &["taktvale-pack"],
        "viewer/alder-reach" => &[
            "taktvale-alder",
            "taktvale-host",
            "taktvale-localization",
            "taktvale-replay",
            "taktvale-settlement",
            "taktvale-view",
        ],
        "viewer/emberford" => &["taktvale-emberford", "taktvale-localization"],
        "viewer/player" => &["taktvale-player", "taktvale-localization"],
        "viewer/presentation" => &["taktvale-view"],
        _ => return Vec::new(),
    };
    let variants: &[&[&str]] = match dir {
        "action" => &[&[], ONLINE],
        _ => &[&[]],
    };
    variants
        .iter()
        .map(|&features| Policy {
            local,
            windows: match dir {
                "viewer/emberford" => &[
                    "taktvale-compound",
                    "taktvale-expedition",
                    "taktvale-host",
                    "taktvale-replay",
                    "taktvale-space",
                ],
                _ => &[],
            },
            features,
            player: matches!(
                dir,
                "viewer/alder-reach" | "viewer/emberford" | "viewer/player"
            ),
        })
        .collect()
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
        let online = self.features == ONLINE;
        let mut actual = BTreeSet::new();
        for line in tree.lines() {
            let (line, features) = line.split_once('\t').unwrap_or((line, ""));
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
            let features = features.trim_end_matches(" (*)");
            ensure!(
                name != "taktvale-host" || features.is_empty() || (online && features == "online"),
                "Unexpected {features} of {name} in {dir} production dependencies"
            );
            ensure!(
                !matches!(name, "winit" | "wgpu")
                    && (online || !matches!(name, "rustls" | "rcgen" | "aws-lc-rs"))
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
        &["action/host/", "action/replay/", "action/tests/standalone/"],
    ),
    (
        "action/expedition",
        &[
            "action/host/",
            "action/replay/",
            "action/space/",
            "action/tests/standalone/",
            "physics/compound/",
        ],
    ),
    ("action/host", &[]),
    (
        "formats/pack",
        &[
            "action/settlement/content/alder-reach.json",
            "viewer/alder-reach/scenes/alder-fair.json",
        ],
    ),
    ("tools/assets", &["formats/pack/", "action/Cargo.lock"]),
    ("viewer/presentation", &["action/space/src/units.rs"]),
    (
        "viewer/alder-reach",
        &[
            "viewer/player/",
            "viewer/presentation/",
            "action/host/",
            "action/package/",
            "action/replay/",
            "action/settlement/",
            "action/space/src/units.rs",
            "localization/",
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
        assert!(suites("action/settlement/content/alder-reach.json\0").contains(&"formats/pack"));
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
            suites("action/space/src/units.rs\0"),
            [
                "action/expedition",
                "viewer/presentation",
                "viewer/alder-reach"
            ]
        );
        assert_eq!(
            suites("action/tests/standalone/common.rs\0"),
            ["action/settlement", "action/expedition"]
        );
        assert_eq!(
            suites("action/host/src/publication.rs\0"),
            [
                "action/settlement",
                "action/expedition",
                "action/host",
                "viewer/alder-reach"
            ]
        );
        assert_eq!(
            suites("action/expedition/content/emberford.json\0"),
            ["action/expedition"]
        );
        assert_eq!(
            suites("viewer/presentation/src/vector.rs\0"),
            ["viewer/presentation", "viewer/alder-reach"]
        );
    }

    #[test]
    fn checks_both_sides_of_the_boundary() {
        let dir = "action/expedition";
        let rule = &policies(dir)[0];
        let row = |name: &&str| format!("{name} v0.1.0\n");
        let base = rule.local.iter().map(row).collect::<String>() + "serde v1.0.0\n";
        let check = |tree: &str| rule.validate(dir, tree, false);
        assert_eq!(check(&base).unwrap(), rule.local);
        check(&format!(
            "{base}serde v1.0.0\tderive (*)\nserde_derive v1.0.0 (proc-macro)\nsyn v1.0.0 (proc-macro) (*)"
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
        assert!(check("taktvale-expedition v0.1.0").is_err());
        for extra in [
            "taktvale-action",
            "taktvale-host",
            "taktvale-settlement",
            "taktvale-view",
            "winit",
            "wgpu-core",
        ] {
            assert!(check(&format!("{base}{extra} v1.0.0 (*)")).is_err());
        }
    }

    #[test]
    fn only_the_room_server_proves_identities_and_nothing_ships_faults() {
        let tree = |dir: &str, host: &str| -> String {
            let policy = &policies(dir)[0];
            let mut names: BTreeSet<_> = policy.local.iter().chain(policy.windows).collect();
            if policy.player {
                names.extend(&NATIVE);
                if cfg!(windows) {
                    names.insert(&"taktvale-shaders");
                }
            }
            let row = |name: &str| match name {
                "taktvale-host" => format!("{name} v1\n{name} v1\t{host} (*)\n"),
                _ => format!("{name} v1\n"),
            };
            names.into_iter().map(|name| row(name)).collect()
        };
        for dir in ["action", "viewer/alder-reach", "viewer/emberford"] {
            let plain = &policies(dir)[0];
            plain.validate(dir, &tree(dir, ""), true).unwrap();
            for features in ["faults", "faults,online", "online"] {
                assert!(plain.validate(dir, &tree(dir, features), true).is_err());
            }
            for secure in ["rustls", "rcgen", "aws-lc-rs"] {
                let tree = tree(dir, "") + secure + " v1\n";
                assert!(plain.validate(dir, &tree, true).is_err());
            }
        }
        let [_, room] = &policies("action")[..] else {
            panic!("Expected the room server");
        };
        let secure = "rustls v1\nrcgen v1\naws-lc-rs v1\n";
        let check = |host: &str| room.validate("action", &(tree("action", host) + secure), true);
        check("online").unwrap();
        assert!(check("faults").is_err());
        assert!(check("faults,online").is_err());
    }

    #[test]
    fn only_the_windows_players_link_the_native_renderer() {
        let words = "taktvale-localization v1\n";
        let row = |name: &str| format!("{name} v1\n");
        let shared = ["taktvale-host", "taktvale-replay"].map(row).concat();
        let trip = ["taktvale-compound", "taktvale-expedition", "taktvale-space"]
            .map(row)
            .concat()
            + &shared;
        for (dir, base, only) in [
            (
                "viewer/alder-reach",
                format!(
                    "taktvale-alder v1\ntaktvale-settlement v1\ntaktvale-view v1\n{words}{shared}"
                ),
                "",
            ),
            (
                "viewer/emberford",
                format!("taktvale-emberford v1\n{words}"),
                trip.as_str(),
            ),
            ("viewer/player", format!("taktvale-player v1\n{words}"), ""),
        ] {
            let rule = &policies(dir)[0];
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
