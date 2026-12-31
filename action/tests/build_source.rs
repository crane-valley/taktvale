#![cfg(feature = "online-play")]

#[path = "../sources.rs"]
mod sources;

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn repo() -> PathBuf {
    let action = Path::new(env!("CARGO_MANIFEST_DIR"));
    action.parent().unwrap().canonicalize().unwrap()
}

fn build(target: &Path) -> String {
    let done = Command::new(env!("CARGO"))
        .args(["build", "--quiet", "--locked", "--features", "online-play"])
        .args(["--bin", "taktvale-online", "--target-dir"])
        .arg(target)
        .env_remove("CARGO_BUILD_TARGET")
        .status()
        .unwrap();
    assert!(done.success());
    fs::read_to_string(target.join("debug/taktvale-online.d")).unwrap()
}

fn compiled(repo: &Path) -> BTreeSet<String> {
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shipped");
    let rule = build(&target);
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
fn the_room_identity_covers_every_file_of_the_online_build() {
    let repo = repo();
    let found = sources::find(&repo).unwrap();
    assert_eq!(
        sources::digest(&repo, &found.files).unwrap(),
        env!("ACTION_SOURCE")
    );
    let listed: BTreeSet<_> = found.files.into_iter().collect();
    let compiled = compiled(&repo);
    for path in [
        "action/expedition/src/frontier/contact.rs",
        "action/expedition/src/frames.json",
        "action/settlement/src/frames.json",
    ] {
        assert!(compiled.contains(path), "{path}");
    }
    assert_eq!(compiled.difference(&listed).next(), None);
}
