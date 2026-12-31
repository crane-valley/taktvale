use crate::sources::{self, Sources};
use std::{env, fs, io, path::Path};

const REPO: &str = "../..";

/// The sources that decide what one game does with an input. What only stores,
/// serves or shows a world lives in `src/host` and does not belong to them.
pub fn find(repo: &Path, game: &str, shared: &[&str]) -> io::Result<Sources> {
    let own = ["build.rs", "content", "src"].map(|part| format!("{game}/{part}"));
    let inputs: Vec<_> = own
        .iter()
        .map(String::as_str)
        .chain(shared.iter().copied())
        .collect();
    let host = ["bin", "host", "host.rs"].map(|part| format!("{game}/src/{part}"));
    sources::find(repo, &inputs, &host)
}

/// Writes `rules.sha256` from the build script of a game.
pub fn write(game: &str, shared: &[&str]) -> io::Result<()> {
    let repo = Path::new(REPO);
    let found = find(repo, game, shared)?;
    for name in found.files.iter().chain(&found.folders) {
        println!("cargo:rerun-if-changed={REPO}/{name}");
    }
    let out = env::var_os("OUT_DIR").ok_or(io::ErrorKind::NotFound)?;
    fs::write(
        Path::new(&out).join("rules.sha256"),
        sources::digest(repo, &found.files)?,
    )
}
