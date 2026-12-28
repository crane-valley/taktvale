//! Direct HLSL path for a closed set of application-owned entry points.
use super::{Dxc, content_identity, derived, identity, run_dxc};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{
    fmt::Write,
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const FLAGS: &[&str] = &["-HV", "2021", "-Ges", "-WX", "-O3"];
const ENTRIES: [(&str, &str); 22] = [
    ("sun_vs", "vs_6_0"),
    ("lamp_vs", "vs_6_0"),
    ("scene_vs", "vs_6_0"),
    ("scene_ps", "ps_6_0"),
    ("hud_vs", "vs_6_0"),
    ("hud_ps", "ps_6_0"),
    ("resolve_vs", "vs_6_0"),
    ("resolve_ps", "ps_6_0"),
    ("articulate", "cs_6_0"),
    ("painted_ps", "ps_6_0"),
    ("settlement_ps", "ps_6_0"),
    ("settlement_vs", "vs_6_0"),
    ("settlement_sun_vs", "vs_6_0"),
    ("valley_ps", "ps_6_0"),
    ("particle_ps", "ps_6_0"),
    ("linear_ground_ps", "ps_6_0"),
    ("painted_trail_ps", "ps_6_0"),
    ("painted_court_ps", "ps_6_0"),
    ("settlement_local_ps", "ps_6_0"),
    ("valley_trail_ps", "ps_6_0"),
    ("linear_plain_ps", "ps_6_0"),
    ("textured_ps", "ps_6_0"),
];

pub fn build_stage(dxc: &Dxc, out: &Path, source: &str, lock: &[u8], build: &[u8]) -> Result<()> {
    // Keep the fingerprint complete until the cooker tracks include files.
    ensure!(
        !source.contains('#'),
        "Stage shaders must be self-contained"
    );
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let name = format!("stage-dxil-{}-{nonce}", std::process::id());
    let temp = out.join(&name);
    ensure!(temp.is_absolute(), "Expected an absolute build directory");
    let temp = super::sdk::create_shader_dir(&temp)?;
    let hlsl = temp.join("stage.hlsl");
    fs::write(&hlsl, source)?;
    let toolchain = dxc.identities()?;
    let version = String::from_utf8(run_dxc(dxc.command().arg("--version"))?.stdout)?;
    ensure!(!version.trim().is_empty(), "Missing DXC version");
    let mut entries = Vec::new();
    let mut bytecode = blake3::Hasher::new();
    let mut include = String::new();
    for (entry, profile) in ENTRIES {
        let file = format!("{entry}.dxil");
        let path = temp.join(&file);
        run_dxc(
            dxc.command()
                .args(FLAGS)
                .args(["-T", profile, "-E", entry, "-Fo"])
                .arg(&path)
                .arg(&hlsl),
        )
        .with_context(|| format!("compile stage entry {entry} as {profile}"))?;
        let bytes = fs::read(&path)?;
        ensure!(
            bytes.starts_with(b"DXBC"),
            "Invalid shader container for {entry}"
        );
        // The optional base-colour pipeline always bypasses the stage library.
        // Keep existing libraries valid when only this uncached pass changes.
        if entry != "textured_ps" {
            bytecode.update(blake3::hash(entry.as_bytes()).as_bytes());
            bytecode.update(blake3::hash(&bytes).as_bytes());
        }
        entries.push(json!({"name":entry,"profile":profile,"dxil":derived(&file,&bytes)}));
        writeln!(
            include,
            "const {}:&[u8]=include_bytes!(\"{name}/{file}\");",
            entry.to_ascii_uppercase()
        )?;
    }
    ensure!(
        toolchain == dxc.identities()?,
        "DXC changed while building stage shaders"
    );
    let mut manifest = json!({
        "version":1,"target":"d3d12","dxc_version":version.trim(),"toolchain":toolchain,
        "flags":FLAGS,"arguments":["-T","{profile}","-E","{name}","-Fo","{dxil.name}","stage.hlsl"],
        "source":derived("stage.hlsl",source.as_bytes()),"entries":entries,
        "build_dependencies":[identity("rhi/d3d12/Cargo.lock",lock),identity("build.rs",build),
            identity("lib.rs",include_bytes!("lib.rs")),identity("sdk.rs",include_bytes!("sdk.rs")),
            identity("stage.rs",include_bytes!("stage.rs"))]
    });
    manifest["artifact_identity"] = content_identity(&serde_json::to_vec(&manifest)?);
    fs::write(
        temp.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    writeln!(
        include,
        "pub const SHADER_MANIFEST:&str=include_str!(\"{name}/manifest.json\");"
    )?;
    writeln!(
        include,
        "const STAGE_DXIL_KEY: [u8; 32] = {:?};",
        bytecode.finalize().as_bytes()
    )?;
    let staged = temp.join("stage_dxil.rs");
    fs::write(&staged, include)?;
    fs::rename(staged, out.join("stage_dxil.rs"))
        .context("publish the complete stage shader include")
}
