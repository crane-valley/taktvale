use super::{capture::Capture, *};

#[path = "../../../../../action/sources.rs"]
mod sources;

pub fn source(root: &Path) -> Result<String> {
    Ok(sources::digest(root, &sources::find(root)?.files)?)
}

pub fn emitted(root: &Path, capture: &Capture, env: &Value, watched: &Names) -> Result<String> {
    let found = sources::find(root)?;
    let listed: Names = found.files.iter().chain(&found.folders).cloned().collect();
    ensure!(
        *watched == listed,
        "The action build watches other files than it digests"
    );
    let source = sources::digest(root, &found.files)?;
    for (key, value) in [
        ("ACTION_SOURCE", source.as_str()),
        ("ACTION_PROFILE", &capture.profile),
        ("ACTION_TARGET", &capture.target),
        (
            "ACTION_RUSTC",
            capture.compiler.lines().next().context("compiler")?,
        ),
    ] {
        ensure!(
            env.as_array()
                .context("Missing action build environment")?
                .iter()
                .any(|v| v[0] == key && v[1] == value),
            "Cargo emitted a different {key}"
        );
    }
    Ok(source)
}

pub fn of(c: &Capture) -> Result<Value> {
    fn id(label: &str, value: impl Serialize) -> Result<String> {
        Ok(digest(&serde_json::to_vec(&(
            "taktvale-build-review-v1",
            label,
            value,
        ))?))
    }
    let mut ids = json!({
        "build": id("build", (&c.product, &c.target, &c.compiler, &c.cargo, &c.profile, &c.flags,
            &c.features, &c.packages, &c.inputs, &c.generated, &c.sdk, &c.binary))?,
        "binary": c.binary,
        "source": c.source,
        "package": c.kit.as_ref().map(|kit| id("package",&kit["files"])).transpose()?,
    });
    if c.inputs.keys().any(|p| p.starts_with("viewer/")) {
        let client = |path: &str| {
            let folders = ["viewer/", "client/", "render/", "rhi/", "shell/"];
            path.starts_with("tools/shaders/") || folders.iter().any(|f| path.starts_with(f))
        };
        let sources: Files = c
            .inputs
            .iter()
            .filter(|(n, _)| client(n))
            .map(|(n, h)| (n.clone(), h.clone()))
            .collect();
        let cooked: Files = c
            .generated
            .iter()
            .filter(|(n, _)| n.starts_with("viewer/"))
            .map(|(n, h)| (n.clone(), h.clone()))
            .collect();
        let views: Files = c
            .kit
            .as_ref()
            .and_then(|k| k["files"].as_object())
            .into_iter()
            .flatten()
            .filter(|(name, _)| matches!(name.as_str(), "settlement.json" | "cameras.json"))
            .map(|(n, h)| {
                Ok((
                    n.clone(),
                    h.as_str().context("Invalid packaged input")?.into(),
                ))
            })
            .collect::<Result<_>>()?;
        ids["presentation"] = id("presentation", (sources, cooked, &c.sdk, views))?.into();
    }
    Ok(ids)
}
