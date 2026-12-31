use std::{env, path::Path, process::Command};

mod sources;

fn main() {
    let repo = Path::new("..");
    let found = sources::find(repo).expect("list action build inputs");
    for name in found.files.iter().chain(&found.folders) {
        println!("cargo:rerun-if-changed=../{name}");
    }
    let source = sources::digest(repo, &found.files).expect("read action build inputs");
    println!("cargo:rustc-env=ACTION_SOURCE={source}");
    let version = Command::new(env::var_os("RUSTC").unwrap())
        .arg("-V")
        .output()
        .expect("rustc version");
    assert!(version.status.success());
    println!(
        "cargo:rustc-env=ACTION_RUSTC={}",
        String::from_utf8(version.stdout).unwrap().trim()
    );
    for key in ["TARGET", "PROFILE"] {
        println!("cargo:rustc-env=ACTION_{key}={}", env::var(key).unwrap());
    }
}
