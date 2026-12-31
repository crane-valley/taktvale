use std::{env, fs, path::PathBuf};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=content/bellback.physics.json");
    let rig = taktvale_compound::Rig::read_json(include_bytes!("content/bellback.physics.json"))
        .expect("compile Bellback physics");
    fs::write(out.join("bellback.tvcp"), rig.cook()).expect("write Bellback physics");
    #[cfg(feature = "host")]
    taktvale_host::rules::write(
        "action/expedition",
        &[
            "action/replay/src",
            "action/space/content",
            "action/space/src",
            "physics/compound/src",
        ],
    )
    .expect("digest the expedition rules");
}
