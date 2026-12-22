#[cfg(all(
    windows,
    any(feature = "forest", feature = "compat-probe", feature = "stage")
))]
fn main() {
    if let Err(error) = build() {
        panic!("compile Taktvale D3D12 shaders: {error:?}");
    }
}

#[cfg(all(
    windows,
    any(feature = "forest", feature = "compat-probe", feature = "stage")
))]
fn build() -> Result<(), Box<dyn std::error::Error>> {
    use std::{env, path::PathBuf};
    use taktvale_forest_shaders::Dxc;

    for name in ["TAKTVALE_DXC", "ProgramFiles(x86)"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.lock");
    #[cfg(any(feature = "forest", feature = "compat-probe"))]
    println!("cargo:rerun-if-changed=../../viewer/Cargo.lock");
    #[cfg(feature = "forest")]
    for path in taktvale_forest_shaders::forest_input_paths() {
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
    #[cfg(feature = "stage")]
    {
        println!("cargo:rerun-if-changed=src/stage/stage.hlsl");
        taktvale_forest_shaders::build_stage(
            &dxc,
            &out,
            include_str!("src/stage/stage.hlsl"),
            include_bytes!("Cargo.lock"),
            include_bytes!("build.rs"),
        )?;
    }
    #[cfg(feature = "forest")]
    taktvale_forest_shaders::build_forest(&dxc, &out, include_bytes!("Cargo.lock"))?;
    #[cfg(feature = "compat-probe")]
    build_probe(&dxc, &out)?;
    Ok(())
}

#[cfg(not(all(
    windows,
    any(feature = "forest", feature = "compat-probe", feature = "stage")
)))]
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
}

#[cfg(all(windows, feature = "compat-probe"))]
fn build_probe(
    dxc: &taktvale_forest_shaders::Dxc,
    out: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    use std::{
        fmt::Write,
        fs,
        path::Path,
        time::{SystemTime, UNIX_EPOCH},
    };

    let sources = Path::new("../../tools/forest-compat/src");
    println!("cargo:rerun-if-changed=../../tools/forest-compat/Cargo.lock");
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let mut generated = String::new();
    for (name, entries) in [
        ("fetch", &["fetch", "capture"][..]),
        ("sample", &["sample_view"][..]),
        ("gradient", &["footprint"][..]),
        (
            "coverage",
            &["screen", "alpha", "controlled", "read_masks"][..],
        ),
    ] {
        let source = sources.join(format!("{name}.wgsl"));
        println!("cargo:rerun-if-changed={}", source.display());
        let directory = format!("compat-{name}-{}-{nonce}", std::process::id());
        let compiled = taktvale_forest_shaders::compile_file(
            dxc,
            &out.join(&directory),
            &source,
            include_bytes!("../../tools/forest-compat/Cargo.lock"),
        )?;
        if compiled.entries != entries {
            return Err(
                format!("Unexpected entry points for {name}: {:?}", compiled.entries).into(),
            );
        }
        for entry in entries {
            writeln!(
                generated,
                "const {}: &[u8] = include_bytes!(\"{directory}/{entry}.dxil\");",
                entry.to_ascii_uppercase(),
            )?;
        }
        writeln!(
            generated,
            "const {}_IDENTITY: &str = include_str!(\"{directory}/manifest.json\");",
            name.to_ascii_uppercase(),
        )?;
    }
    fs::write(out.join("compat_shaders.rs"), generated)?;
    Ok(())
}
