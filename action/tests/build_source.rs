#![cfg(feature = "online-play")]

#[path = "../sources.rs"]
mod sources;

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use taktvale_expedition::host::Timeline;
use taktvale_host::{
    journal::{Hash, World},
    rules,
};
use taktvale_settlement::Camp;

fn repo() -> PathBuf {
    let action = Path::new(env!("CARGO_MANIFEST_DIR"));
    action.parent().unwrap().canonicalize().unwrap()
}

fn compiled(repo: &Path, folder: &str, args: &[&str], rule: &str) -> BTreeSet<String> {
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join(folder);
    let done = Command::new(env!("CARGO"))
        .args(["build", "--quiet", "--locked", "--target-dir"])
        .arg(&target)
        .args(args)
        .env_remove("CARGO_BUILD_TARGET")
        .status()
        .unwrap();
    assert!(done.success());
    let rule = fs::read_to_string(target.join("debug").join(rule)).unwrap();
    let target = target.canonicalize().unwrap();
    let (_, inputs) = rule.trim_end().split_once(": ").unwrap();
    inputs
        .replace("\\ ", "\0")
        .split(' ')
        .map(|path| {
            PathBuf::from(path.replace('\0', " "))
                .canonicalize()
                .unwrap()
        })
        .filter(|path| path.is_file() && !path.starts_with(&target))
        .map(|path| {
            let name = path.strip_prefix(repo).unwrap().to_str().unwrap();
            name.replace('\\', "/")
        })
        .collect()
}

#[test]
fn the_source_digest_covers_every_file_of_the_online_build() {
    let repo = repo();
    let found = sources::find(&repo).unwrap();
    assert_eq!(
        sources::digest(&repo, &found.files).unwrap(),
        env!("ACTION_SOURCE")
    );
    let listed: BTreeSet<_> = found.files.into_iter().collect();
    let online = ["--features", "online-play", "--bin", "taktvale-online"];
    let compiled = compiled(&repo, "shipped", &online, "taktvale-online.d");
    for path in [
        "action/expedition/src/frontier/contact.rs",
        "action/host/src/session/wire.rs",
    ] {
        assert!(compiled.contains(path), "{path}");
    }
    assert_eq!(compiled.difference(&listed).next(), None);
}

#[test]
fn the_rules_digest_of_a_game_covers_every_file_of_its_rules() {
    let repo = repo();
    let games: [(&str, Hash, &[&str]); 2] = [
        (
            "expedition",
            Timeline::RULES,
            &[
                "action/replay/src",
                "action/space/content",
                "action/space/src",
                "physics/compound/src",
            ],
        ),
        ("settlement", Camp::RULES, &["action/replay/src"]),
    ];
    for (game, used, shared) in games {
        let own = format!("action/{game}");
        let found = rules::find(&repo, &own, shared).unwrap();
        let used: String = used.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(sources::digest(&repo, &found.files).unwrap(), used);
        let listed: BTreeSet<_> = found.files.into_iter().collect();
        let package = format!("taktvale-{game}");
        let rule = format!("libtaktvale_{game}.d");
        let args = ["-p", &package, "--lib", "--features", "host"];
        let mut compiled = compiled(&repo, "rules", &args, &rule);
        assert!(compiled.contains(&format!("{own}/src/lib.rs")));
        let host = format!("{own}/src/host");
        let folders = ["action/host/", &format!("{host}/")];
        compiled.retain(|name| {
            *name != format!("{host}.rs") && !folders.iter().any(|folder| name.starts_with(folder))
        });
        assert_eq!(compiled.difference(&listed).next(), None, "{game}");
    }
}
