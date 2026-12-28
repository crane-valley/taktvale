use anyhow::{Result, bail};
use std::{env, ffi::OsString, path::Path};
use taktvale_forest_compat::{archive, archive::Pack, run};

use capture::digest as hash;

const DIM: u32 = 1024;
const DEPTH_BYTES: usize = (DIM * DIM * 4) as usize;
#[cfg(test)]
mod compression;
#[path = "../../../viewer/examples/forest_shadow/depth.rs"]
mod depth;
mod reports;
mod shadow;
#[path = "../../../viewer/examples/forest_pack/write.rs"]
mod write;

#[cfg(all(windows, target_arch = "x86_64", feature = "native-probe"))]
mod native;
#[cfg(feature = "fir-creek")]
mod reference;

mod capture {
    use sha2::{Digest, Sha256};
    pub fn digest(data: &[u8]) -> String {
        format!("{:x}", Sha256::digest(data))
    }
}

fn execute(args: &[OsString]) -> Result<serde_json::Value> {
    match args {
        [mode, source, destination] if mode == "reindex" => {
            Pack::open(Path::new(source))?.reindex(Path::new(destination))
        }
        [mode, source, destination] if mode == "compress" => {
            write::compress(Path::new(source), Path::new(destination))
        }
        [mode, file] if mode == "cpu" => run(&Pack::open(Path::new(file))?, None),
        [mode, file, normal, opaque, bands] if mode == "shadow-check" => reports::check(
            &Pack::open(Path::new(file))?,
            [normal, opaque, bands].map(Path::new),
        ),
        [mode, kind, file, output] if mode == "shadow-control" => shadow::create(
            shadow::Control::parse(kind)?,
            &Pack::open(Path::new(file))?,
            Path::new(output),
        ),
        #[cfg(feature = "fir-creek")]
        [mode, file] if mode == "vulkan" => reference::run(&Pack::open(Path::new(file))?, None),
        #[cfg(feature = "fir-creek")]
        [mode, file, dll] if mode == "dx12" => {
            reference::run(&Pack::open(Path::new(file))?, Some(Path::new(dll)))
        }
        #[cfg(feature = "fir-creek")]
        [mode, file, dll] if mode == "compare" => {
            reference::compare(&Pack::open(Path::new(file))?, Path::new(dll))
        }
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-probe"))]
        [mode, file] if mode == "native" => native::run(&Pack::open(Path::new(file))?, false),
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-probe"))]
        [mode, file, debug] if mode == "native" && debug == "--debug" => {
            native::run(&Pack::open(Path::new(file))?, true)
        }
        #[cfg(all(
            windows,
            target_arch = "x86_64",
            feature = "native-probe",
            feature = "dx12-reference"
        ))]
        [mode, file, dll] if mode == "compare-all" => {
            reference::compare_all(&Pack::open(Path::new(file))?, Path::new(dll))
        }
        _ => bail!(concat!(
            "Expected cpu PACK | compress PACK NEW_PACK | reindex PACK NEW_PACK | shadow-control (opaque or mip-bands) PACK NEW_TVF | ",
            "shadow-check PACK NORMAL_DIR OPAQUE_DIR BANDS_DIR | ",
            "with --features fir-creek, vulkan PACK | ",
            "with --features dx12-reference, (dx12 or compare) PACK ABSOLUTE_DXCOMPILER_DLL | ",
            "on Windows x64 with --features native-probe, native PACK [--debug] | ",
            "with both features, compare-all PACK ABSOLUTE_DXCOMPILER_DLL"
        )),
    }
}

fn main() -> std::process::ExitCode {
    match execute(&env::args_os().skip(1).collect::<Vec<_>>()) {
        Ok(report) => {
            println!("{report}");
            std::process::ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{}", serde_json::json!({"error":format!("{err:#}")}));
            std::process::ExitCode::FAILURE
        }
    }
}
