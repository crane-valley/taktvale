//! The suite and the standalone expedition use the same checked physics product.
use std::{env, fs, path::PathBuf};

pub fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let rig = taktvale_compound::Rig::read_json(include_bytes!("bellback.physics.json"))
        .expect("compile Bellback physics");
    fs::write(out.join("bellback.tvcp"), rig.cook()).expect("write Bellback physics");
}
