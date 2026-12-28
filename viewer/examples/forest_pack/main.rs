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
mod procedural;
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
        [op, source, target] if op == "reindex" => {
            archive::Pack::open(Path::new(source))?.reindex(Path::new(target))?
        }
        [op, source, target, seed] if op == "recook-trail" => {
            procedural::recook(Path::new(source), Path::new(target), seed.parse()?)?
        }
        [op, source, target] if op == "compress" => {
            write::compress(Path::new(source), Path::new(target))?
        }
        [op, folder, target, options @ ..] if matches!(op.as_str(), "cook" | "cook-compressed") => {
            let src = sources::Sources::new(Path::new(folder))?;
            let (options, seed) = match options {
                [rest @ .., flag, seed] if flag == "--procedural-trail" => {
                    (rest, Some(seed.parse()?))
                }
                _ => (options, None),
            };
            let crowns = distant::Crowns::parse(options)?;
            let path = Path::new(target);
            let mut out = if op == "cook-compressed" {
                write::Writer::compressed(path)?
            } else {
                write::Writer::start(path)?
            };
            environment::bake(&src, &mut out)?;
            material::terrain(&src, &mut out, seed)?;
            library::bake(&src, &mut out, crowns)?;
            out.finish(path)?.summary()
        }
        _ => bail!(
            "Expected list | fetch CACHE | verify CACHE | cook|cook-compressed CACHE NEW_PACK [sheets|bands|outline|branches] [--procedural-trail SEED] | recook-trail PACK NEW_PACK SEED | compress PACK NEW_PACK | reindex PACK NEW_PACK | check PACK"
        ),
    };
    println!("{result}");
    Ok(())
}
