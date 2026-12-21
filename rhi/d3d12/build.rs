#[cfg(all(windows, feature = "forest"))]
fn main() {
    if let Err(error) = build() {
        panic!("compile Fir Creek shaders: {error}");
    }
}

#[cfg(all(windows, feature = "forest"))]
fn build() -> Result<(), Box<dyn std::error::Error>> {
    use std::{env, path::PathBuf};
    use taktvale_forest_shaders::{Dxc, build_forest, forest_input_paths};

    for name in ["TAKTVALE_DXC", "ProgramFiles(x86)"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed=../../viewer/Cargo.lock");
    for path in forest_input_paths() {
        println!("cargo:rerun-if-changed={}", path.display());
    }

    let executable = PathBuf::from(env::var_os("TAKTVALE_DXC").ok_or(
        "set TAKTVALE_DXC to the absolute x64 dxc.exe path from the installed Windows SDK",
    )?);
    println!("cargo:rerun-if-changed={}", executable.display());
    let dxc = Dxc::from_sdk(&executable)?;
    for path in dxc.input_files() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("Cargo did not set OUT_DIR")?);
    build_forest(&dxc, &out, include_bytes!("Cargo.lock"))?;
    Ok(())
}

#[cfg(not(all(windows, feature = "forest")))]
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
}
