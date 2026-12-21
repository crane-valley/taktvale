use anyhow::{Result, bail};
use std::{env, path::Path};
use taktvale_forest_shaders::{Dxc, compile_file, compile_forest};

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let lock = include_bytes!("../Cargo.lock");
    let output = match args.as_slice() {
        [exe, out] => compile_forest(&Dxc::from_sdk(Path::new(exe))?, Path::new(out), lock)?,
        [exe, out, flag, path] if flag == "--wgsl" => compile_file(
            &Dxc::from_sdk(Path::new(exe))?,
            Path::new(out),
            Path::new(path),
            lock,
        )?,
        _ => bail!(
            "usage: taktvale-forest-shaders <absolute-sdk-dxc.exe> <fresh-output-directory> [--wgsl <file>]"
        ),
    };
    println!(
        "Compiled {} shaders ({})",
        output.entries.len(),
        output.digest
    );
    Ok(())
}
