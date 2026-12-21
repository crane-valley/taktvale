//! Offline preparation of the optional Fir Creek sample.
#[path = "../../src/forest_pack.rs"]
pub mod archive;
mod blocks;
mod distant;
mod environment;
mod gltf;
mod library;
mod material;
mod mesh;
mod needles;
mod sources;
#[path = "../../src/vector.rs"]
pub mod vector;
mod write;
use anyhow::{Result, bail};
use std::{env, path::Path};

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let result = match args.as_slice() {
        [op] if op == "list" => sources::Sources::new(Path::new("."))?.inventory(),
        [op, folder] if matches!(op.as_str(), "verify" | "fetch") => {
            let src = sources::Sources::new(Path::new(folder))?;
            src.check(op == "fetch")?;
            src.inventory()
        }
        [op, path] if op == "check" => {
            let pack = archive::Pack::open(Path::new(path))?;
            pack.verify()?;
            pack.summary()
        }
        [op, folder, target] if op == "cook" => {
            let src = sources::Sources::new(Path::new(folder))?;
            let path = Path::new(target);
            let mut out = write::Writer::start(path)?;
            environment::bake(&src, &mut out)?;
            material::terrain(&src, &mut out)?;
            library::bake(&src, &mut out)?;
            out.finish(path)?.summary()
        }
        _ => bail!("Expected list | fetch CACHE | verify CACHE | cook CACHE NEW_PACK | check PACK"),
    };
    println!("{result}");
    Ok(())
}
