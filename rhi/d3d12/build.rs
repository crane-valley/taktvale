#[cfg(all(windows, feature = "stage"))]
fn main() {
    if let Err(error) = build() {
        panic!("compile Taktvale D3D12 shaders: {error:?}");
    }
}

#[cfg(all(windows, feature = "stage"))]
fn build() -> Result<(), Box<dyn std::error::Error>> {
    use std::{env, path::PathBuf};
    use taktvale_forest_shaders::Dxc;

    for name in ["TAKTVALE_DXC", "ProgramFiles(x86)"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.lock");

    let executable = PathBuf::from(env::var_os("TAKTVALE_DXC").ok_or(
        "set TAKTVALE_DXC to the absolute x64 dxc.exe path from the installed Windows SDK",
    )?);
    println!("cargo:rerun-if-changed={}", executable.display());
    let dxc = Dxc::from_sdk(&executable)?;
    for path in dxc.input_files() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("Cargo did not set OUT_DIR")?);
    println!("cargo:rerun-if-changed=src/stage/stage.hlsl");
    taktvale_forest_shaders::build_stage(
        &dxc,
        &out,
        include_str!("src/stage/stage.hlsl"),
        include_bytes!("Cargo.lock"),
        include_bytes!("build.rs"),
    )?;
    Ok(())
}

#[cfg(not(all(windows, feature = "stage")))]
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
}
