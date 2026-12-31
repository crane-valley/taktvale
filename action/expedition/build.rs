use std::{env, fs, path::PathBuf};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=content/bellback.physics.json");
    let rig = taktvale_compound::Rig::read_json(include_bytes!("content/bellback.physics.json"))
        .expect("compile Bellback physics");
    fs::write(out.join("bellback.tvcp"), rig.cook()).expect("write Bellback physics");
    #[cfg(feature = "host")]
    {
        println!("cargo:rerun-if-changed=src/frames.json");
        let frames = taktvale_host::schema::generate(include_str!("src/frames.json"))
            .expect("validate the fixed wire schema");
        fs::write(out.join("frames.rs"), frames).expect("write wire codecs");
    }
}
