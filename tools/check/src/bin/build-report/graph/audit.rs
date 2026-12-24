//! Check the reviewed product graph against an independently built artifact.
use super::{capture::Capture, *};

fn required(c: &Capture) -> Result<Vec<(&'static str, &'static str)>> {
    let (dir, _) = capture::product(&c.product)?;
    let mut required = Vec::new();
    if dir == "action" || c.compiled.contains_key("action") {
        required.push(("generated:bellback.tvcp", "action/bellback.tvcp"));
    }
    if dir == "viewer/bellback" || c.compiled.contains_key("viewer/bellback") {
        required.extend([
            ("generated:warden.tvcp", "viewer/bellback/warden.tvcp"),
            (
                "generated:bellback-fall.tvcp",
                "viewer/bellback/bellback-fall.tvcp",
            ),
        ]);
    }
    if c.target == "x86_64-pc-windows-msvc" {
        match dir {
            "viewer/fir-creek" => required.push(("shader:forest", "rhi/d3d12/forest_dxil.rs")),
            "viewer/bellback"
            | "viewer/ridgewater"
            | "viewer/alder-reach"
            | "viewer/timber-crossing" => {
                required.push(("shader:stage", "rhi/d3d12/stage_dxil.rs"))
            }
            _ => {}
        }
    }
    Ok(required)
}

fn forbidden(c: &Capture, dir: &str) -> Names {
    let headless = dir == "action";
    let native = dir.starts_with("viewer/");
    let mut result = Names::new();
    if headless {
        for name in c.inputs.keys().chain(c.generated.keys()) {
            if name.starts_with("viewer/")
                || name.starts_with("rhi/")
                || name.starts_with("tools/forest-shaders/")
            {
                result.insert(name.clone());
            }
        }
        result.extend(c.sdk.keys().cloned());
    }
    for pkg in &c.packages {
        let Some(name) = pkg["target"].as_str() else {
            continue;
        };
        if (headless && matches!(name, "winit" | "taktvale_d3d12" | "cpal" | "rodio" | "egui"))
            || ((headless || native) && (name == "wgpu" || name.starts_with("wgpu_")))
        {
            result.insert(name.to_string());
        }
    }
    result
}

pub fn audit(graph: Inventory, c: Capture) -> Result<Value> {
    let dir = capture::product(&c.product)?.0;
    let target = format!("crate:{dir}");
    let owners = graph.owners()?;
    ensure!(
        graph.consumers.contains_key(&target),
        "Unknown product root {dir}"
    );
    let mut undeclared = Names::new();
    let mut other_programs = Vec::new();
    let mut stale = Names::new();
    for (path, hash) in &c.inputs {
        if !owners
            .get(path)
            .is_some_and(|nodes| nodes.contains(&target))
        {
            undeclared.insert(path.clone());
        }
        if graph.files.get(path) != Some(hash) {
            stale.insert(path.clone());
        }
    }
    if let Some(kit) = &c.kit {
        let recipe = kit["recipe"].as_str().context("Missing package recipe")?;
        for name in kit["files"]
            .as_object()
            .context("Missing package files")?
            .keys()
        {
            if (name.ends_with(".exe") || (name.starts_with("taktvale") && !name.contains('.')))
                && kit["verified_binary"] != *name
            {
                other_programs.push(name);
            }
            let generator = match name.rsplit('.').next() {
                Some("tvv") => "generated:scene.tvv",
                Some("tvx") => "generated:journey.tvx",
                Some("tvg") => "generated:portable-game",
                Some("tvc") => "generated:village.tvc",
                Some("tvb") => "generated:campaign.tvb",
                Some("tvf") => "generated:fir-creek.tvf",
                Some("tvfc") => "generated:fir-creek.tvfc",
                _ => continue,
            };
            if !graph
                .dependents(&Names::from([generator.into()]))
                .contains(recipe)
            {
                undeclared.insert(format!("{generator} -> {recipe}"));
            }
        }
        if !graph
            .dependents(&Names::from([target.clone()]))
            .contains(recipe)
        {
            undeclared.insert(recipe.to_owned());
        }
        for (path, hash) in serde_json::from_value::<Files>(kit["checked_sources"].clone())? {
            if !owners
                .get(&path)
                .is_some_and(|nodes| nodes.contains(recipe))
            {
                undeclared.insert(path.clone());
            }
            if graph.files.get(&path) != Some(&hash) {
                stale.insert(path);
            }
        }
    }
    let mut missing = Names::new();
    for path in [
        "toolchain.lock".to_owned(),
        format!("{dir}/Cargo.toml"),
        format!("{dir}/Cargo.lock"),
    ] {
        if !c.inputs.contains_key(&path) {
            missing.insert(path);
        }
    }
    if c.bin_inputs.is_empty() || c.packages.is_empty() {
        missing.insert("compiler evidence".into());
    }
    if c.product == "taktvale-party" && !region::reliable(&c) {
        missing.insert("regional evidence".into());
    }
    for (recipe, path) in required(&c)? {
        let inputs: &[&str] = match recipe {
            "generated:bellback.tvcp" => &[
                "action/src/hunt/bellback.physics.json",
                "action/build.rs",
                "physics/compound/src/cook.rs",
            ],
            "generated:warden.tvcp" => &[
                "viewer/bellback/examples/warden.physics.json",
                "viewer/bellback/build.rs",
                "physics/compound/src/cook.rs",
            ],
            "generated:bellback-fall.tvcp" => &[
                "viewer/bellback/examples/bellback-fall.physics.json",
                "viewer/bellback/build.rs",
                "physics/compound/src/cook.rs",
            ],
            "shader:stage" => &[
                "rhi/d3d12/src/stage/stage.hlsl",
                "rhi/d3d12/build.rs",
                "tools/forest-shaders/src/stage.rs",
            ],
            "shader:forest" => &[
                "viewer/src/expedition/gpu/woodland_shader_sources.rs",
                "rhi/d3d12/build.rs",
                "tools/forest-shaders/src/wgsl.rs",
            ],
            _ => bail!("Unknown generator {recipe}"),
        };
        for input in inputs.iter().copied().chain(
            c.shaders
                .iter()
                .filter(|_| recipe == "shader:forest")
                .filter_map(|shader| shader["source_parts"].as_array())
                .flatten()
                .filter_map(|p| p["name"].as_str()),
        ) {
            if !c.inputs.contains_key(input)
                || !owners.get(input).is_some_and(|set| set.contains(recipe))
            {
                undeclared.insert(format!("{input} -> {recipe}"));
            }
        }
        if !graph
            .dependents(&Names::from([recipe.into()]))
            .contains(&target)
            || !c.generated.contains_key(path)
        {
            missing.insert(recipe.into());
        }
        if recipe.starts_with("shader:") {
            let version = if recipe == "shader:stage" { 1 } else { 2 };
            if c.shaders.len() != 1 || c.shaders[0]["version"] != version || c.sdk.len() != 3 {
                missing.insert("DXIL manifest or SDK".into());
            }
        }
    }
    let forbidden = forbidden(&c, dir);
    let unobserved: Vec<_> = owners
        .iter()
        .filter(|(path, nodes)| nodes.contains(&target) && !c.inputs.contains_key(*path))
        .map(|(path, _)| path)
        .collect();
    let ok = undeclared.is_empty()
        && stale.is_empty()
        && forbidden.is_empty()
        && missing.is_empty()
        && graph.unmatched_patterns.is_empty();
    Ok(
        json!({"format":1,"ok":ok,"advisory_only":true, "skip_checks":false,"can_authorize":false,
        "product":c.product,"target":c.target,"identities":region::identities(&c)?,
        "inputs":c.inputs.len(),"generated":c.generated.len(), "package":c.kit.as_ref().map(|v|&v["verified_binary"]),
        "other_programs":other_programs,"undeclared":undeclared,"stale":stale,"missing":missing,"forbidden":forbidden,
        "unmatched_patterns":graph.unmatched_patterns, "declared_but_unobserved":unobserved}),
    )
}
