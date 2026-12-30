//! Check the actual DXIL set against the source order, SDK and manifest.
use super::*;

fn check_content(id: &Value, bytes: &[u8]) -> Result<()> {
    ensure!(
        id["algorithm"] == "BLAKE3-256" && id["digest"] == blake3::hash(bytes).to_hex().as_str(),
        "Incorrect shader content identity"
    );
    Ok(())
}

fn check_bytes(value: &Value, bytes: &[u8]) -> Result<()> {
    ensure!(
        value["bytes"] == bytes.len() && value["sha256"] == digest(bytes),
        "Stale shader input or output: {}",
        value["name"]
    );
    if let Some(id) = value.get("content_identity") {
        check_content(id, bytes)?;
    }
    Ok(())
}

fn check_recipe(root: &Path, manifest: &Value) -> Result<()> {
    ensure!(manifest["version"] == 1, "Unsupported shader manifest");
    check_bytes(
        &manifest["source"],
        &read(&root.join("rhi/d3d12/src/stage/stage.hlsl"))?,
    )?;
    let dependencies = manifest["build_dependencies"]
        .as_array()
        .context("Missing stage recipe")?;
    let mut seen = Names::new();
    for dep in dependencies {
        let name = dep["name"]
            .as_str()
            .context("Missing shader dependency name")?;
        let source = match name {
            "Cargo.lock" | "rhi/d3d12/Cargo.lock" => "rhi/d3d12/Cargo.lock".to_owned(),
            "build.rs" => "rhi/d3d12/build.rs".to_owned(),
            "lib.rs" | "stage.rs" | "sdk.rs" => format!("tools/forest-shaders/src/{name}"),
            _ => bail!("Unknown shader dependency {name}"),
        };
        check_bytes(dep, &read(&file(root, &source)?)?)?;
        ensure!(seen.insert(source), "Duplicate shader input");
    }
    let expected = Names::from([
        "rhi/d3d12/Cargo.lock".into(),
        "rhi/d3d12/build.rs".into(),
        "tools/forest-shaders/src/lib.rs".into(),
        "tools/forest-shaders/src/sdk.rs".into(),
        "tools/forest-shaders/src/stage.rs".into(),
    ]);
    ensure!(seen == expected, "Incorrect shader recipe");
    Ok(())
}

pub fn verify(root: &Path, path: &Path, inputs: &BTreeSet<PathBuf>, sdk: &Files) -> Result<Value> {
    let m: Value = serde_json::from_slice(&read(path)?)?;
    let mut body = m.clone();
    let identity = body
        .as_object_mut()
        .and_then(|v| v.remove("artifact_identity"))
        .context("Missing shader manifest identity")?;
    check_content(&identity, &serde_json::to_vec(&body)?)?;
    let directory = path.parent().context("Missing shader directory")?;
    check_recipe(root, &m)?;
    let sdk_info = &m["toolchain"];
    let mut tools = Files::new();
    for record in std::iter::once(&sdk_info["executable"]).chain(
        sdk_info["libraries"]
            .as_array()
            .context("Missing DXC libraries")?,
    ) {
        let name = record["name"].as_str().context("Missing SDK tool")?;
        ensure!(!tools.contains_key(name), "Duplicate SDK tool");
        tools.insert(
            name.to_owned(),
            record["sha256"]
                .as_str()
                .context("Missing SDK hash")?
                .into(),
        );
    }
    ensure!(
        tools.len() == 3 && &tools == sdk,
        "Mismatched DXC input files"
    );
    let mut actual = Names::new();
    for input in inputs {
        if input.parent() == Some(directory) && input.extension().is_some_and(|ext| ext == "dxil") {
            actual.insert(portable(input.strip_prefix(directory)?)?);
        }
    }
    let mut requested = Names::new();
    for entry in m["entries"].as_array().context("Missing DXIL entries")? {
        let name = format!(
            "{}.dxil",
            entry["name"].as_str().context("Missing shader entry")?
        );
        ensure!(
            entry["dxil"]["name"] == name
                && entry["dxil"]["content_identity"].is_object()
                && actual.contains(&name)
                && requested.insert(name.clone()),
            "Unexpected DXIL entry {name}"
        );
        check_bytes(&entry["dxil"], &read(&file(directory, &name)?)?)?;
    }
    ensure!(
        !requested.is_empty() && requested == actual,
        "Unexpected compiled shader set"
    );
    let hlsl = &m["source"];
    ensure!(
        hlsl["content_identity"].is_object(),
        "Missing HLSL content identity"
    );
    check_bytes(
        hlsl,
        &read(&file(
            directory,
            hlsl["name"].as_str().context("Missing HLSL file")?,
        )?)?,
    )?;
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_digests_follow_the_same_shader_bytes() -> Result<()> {
        let dxil = b"DXBC";
        let mut entry = json!({"bytes":dxil.len(),"sha256":digest(dxil),
            "content_identity":{"algorithm":"BLAKE3-256","digest":blake3::hash(dxil).to_hex().as_str()}});
        check_bytes(&entry, dxil)?;
        assert!(check_bytes(&entry, b"DXCC").is_err());
        entry["sha256"] = json!(digest(b"DXCC"));
        assert!(check_bytes(&entry, b"DXCC").is_err());
        Ok(())
    }
}
