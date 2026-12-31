use super::{capture::Capture, *};

struct Generated {
    recipe: &'static str,
    path: &'static str,
    inputs: &'static [&'static str],
}

const BELLBACK: Generated = Generated {
    recipe: "generated:bellback.tvcp",
    path: "action/expedition/bellback.tvcp",
    inputs: &[
        "action/expedition/build.rs",
        "action/expedition/content/bellback.physics.json",
        "physics/compound/src/cook.rs",
    ],
};
const RULES: [(&str, Generated); 2] = [
    (
        "action/expedition",
        Generated {
            recipe: "generated:expedition/rules.sha256",
            path: "action/expedition/rules.sha256",
            inputs: &[
                "action/expedition/build.rs",
                "action/expedition/src/hunt.rs",
                "action/host/src/rules.rs",
                "action/host/src/sources.rs",
                "action/replay/src/replay.rs",
                "action/space/src/units.rs",
                "physics/compound/src/cook.rs",
            ],
        },
    ),
    (
        "action/settlement",
        Generated {
            recipe: "generated:settlement/rules.sha256",
            path: "action/settlement/rules.sha256",
            inputs: &[
                "action/host/src/rules.rs",
                "action/host/src/sources.rs",
                "action/replay/src/replay.rs",
                "action/settlement/build.rs",
                "action/settlement/src/economy.rs",
            ],
        },
    ),
];
const SHADERS: Generated = Generated {
    recipe: "generated:shaders",
    path: "viewer/player/shaders.rs",
    inputs: &[
        "render/kit/hlsl/taktvale/draw.hlsli",
        "tools/shaders/src/build.rs",
        "viewer/player/build.rs",
        "viewer/player/shaders/world.hlsl",
        "viewer/player/src/gpu/layout.rs",
    ],
};

fn required(c: &Capture, dir: &str) -> Vec<&'static Generated> {
    let mut required = Vec::new();
    if c.compiled.contains_key("action/expedition") {
        required.push(&BELLBACK);
    }
    if c.compiled.contains_key("action/host") {
        for (game, rules) in &RULES {
            if c.compiled.contains_key(*game) {
                required.push(rules);
            }
        }
    }
    if c.target == "x86_64-pc-windows-msvc" && dir.starts_with("viewer/") {
        required.push(&SHADERS);
    }
    required
}

fn forbidden(c: &Capture, dir: &str) -> Names {
    let headless = dir == "action" || dir.starts_with("action/") || dir.starts_with("formats/");
    let native = dir.starts_with("viewer/");
    let mut result = Names::new();
    if headless {
        for name in c.inputs.keys().chain(c.generated.keys()) {
            let folders = ["viewer/", "client/", "render/", "rhi/", "shell/"];
            if name.starts_with("tools/shaders/") || folders.iter().any(|f| name.starts_with(f)) {
                result.insert(name.clone());
            }
        }
        result.extend(c.sdk.keys().cloned());
    }
    for pkg in &c.packages {
        let Some(name) = pkg["target"].as_str() else {
            continue;
        };
        if (headless && matches!(name, "taktvale_d3d12" | "cpal" | "rodio" | "egui"))
            || ((headless || native)
                && (matches!(name, "winit" | "wgpu") || name.starts_with("wgpu_")))
        {
            result.insert(name.to_string());
        }
    }
    result
}

// Check actual compiler inputs as well as Cargo edges. A path import or an
// embedded asset can bypass a perfectly clean production package graph.
fn foreign(c: &Capture, dir: &str) -> Names {
    const SHARED: [&str; 3] = ["action/", "formats/", "physics/"];
    let own: &[&str] = match dir {
        "action/expedition" => &[
            "action/Cargo.",
            "action/expedition/",
            "action/replay/",
            "action/space/",
            "physics/compound/",
        ],
        "action/settlement" => &["action/Cargo.", "action/replay/", "action/settlement/"],
        "viewer/alder-reach" => &[
            "action/host/",
            "action/replay/",
            "action/settlement/",
            "action/space/",
        ],
        "viewer/emberford" => &[
            "action/expedition/",
            "action/host/",
            "action/replay/",
            "action/space/",
            "physics/compound/",
        ],
        _ => return Names::new(),
    };
    c.inputs
        .keys()
        .chain(c.generated.keys())
        .filter(|name| SHARED.iter().any(|folder| name.starts_with(folder)))
        .filter(|name| !own.iter().any(|folder| name.starts_with(folder)))
        .cloned()
        .collect()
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
    let mut forbidden = forbidden(&c, dir);
    forbidden.extend(foreign(&c, dir));
    for path in [
        "toolchain.lock".to_owned(),
        format!("{dir}/Cargo.toml"),
        format!("{}/Cargo.lock", capture::workspace(dir)),
    ] {
        if !c.inputs.contains_key(&path) {
            missing.insert(path);
        }
    }
    if c.bin_inputs.is_empty() || c.packages.is_empty() {
        missing.insert("compiler evidence".into());
    }
    for &Generated {
        recipe,
        path,
        inputs,
    } in required(&c, dir)
    {
        for &input in inputs {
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
        if recipe == SHADERS.recipe && !c.sdk.contains_key("dxcompiler.dll") {
            missing.insert("shader compiler".into());
        }
    }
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
        "product":c.product,"target":c.target,"identities":identity::of(&c)?,
        "inputs":c.inputs.len(),"generated":c.generated.len(), "package":c.kit.as_ref().map(|v|&v["verified_binary"]),
        "other_programs":other_programs,"undeclared":undeclared,"stale":stale,"missing":missing,"forbidden":forbidden,
        "unmatched_patterns":graph.unmatched_patterns, "declared_but_unobserved":unobserved}),
    )
}
