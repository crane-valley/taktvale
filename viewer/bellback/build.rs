use std::{env, fs, path::PathBuf};

fn main() {
    taktvale_localization::build(&[
        "../src/player_services/common.tsv",
        "src/hud/strings.tsv",
        "src/hud/story.tsv",
        "src/hud/dialogue.tsv",
    ]);
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for model in ["warden", "bellback-fall"] {
        let source = format!("examples/{model}.physics.json");
        println!("cargo:rerun-if-changed={source}");
        let bytes = fs::read(&source).expect("read presentation physics");
        let rig = taktvale_compound::Rig::read_json(&bytes).expect("compile presentation physics");
        fs::write(out.join(format!("{model}.tvcp")), rig.cook())
            .expect("write presentation physics");
    }
}
