use super::*;

fn fixture() -> Inventory {
    let mut graph = Inventory::default();
    for name in ["cooker.rs", "credits.md", "extra.md"] {
        graph.files.insert(name.into(), digest(name.as_bytes()));
    }
    graph.add("cook", &["cooker.rs"], &[], &[]);
    graph.add("player", &[], &["cook"], &[]);
    graph.add("kit", &["credits.md"], &["player"], &[]);
    graph
}

#[test]
fn both_graphs_cover_deletions_renames_and_lost_edges() -> Result<()> {
    let mut next = fixture();
    let hash = next.files.remove("credits.md").unwrap();
    next.files.insert("legal.md".into(), hash);
    next.consumers.get_mut("kit").unwrap().inputs = Names::from(["legal.md".into()]);
    next.consumers.get_mut("player").unwrap().needs.clear();
    next.files.remove("extra.md");
    let result = impact(fixture(), next)?;
    assert_eq!(result["unknown"], json!(["extra.md"]));
    assert_eq!(result["affected"], json!(["cook", "kit", "player"]));
    assert_eq!(
        result["changes"][0],
        json!({"change":"owners_changed","path":"cooker.rs",
        "before":["cook","kit","player"],"after":["cook"]})
    );
    assert_eq!(result["changes"][1]["change"], "removed");
    assert_eq!(result["changes"][3]["change"], "added");
    assert_eq!(result["skip_checks"], false);
    assert_eq!(impact(fixture(), fixture())?["changes"], json!([]));
    Ok(())
}

#[test]
fn input_lists_include_transitive_generators_and_exclude_other_products() -> Result<()> {
    let mut graph = fixture();
    graph.add("cook", &[], &[], &["SDK"]);
    let selected = inputs(graph, "player")?;
    assert_eq!(selected["ok"], true);
    assert_eq!(selected["prerequisites"], json!(["cook", "player"]));
    assert_eq!(selected["external"], json!(["SDK"]));
    assert_eq!(selected["files"], json!({"cooker.rs":digest(b"cooker.rs")}));
    assert!(inputs(fixture(), "unknown").is_err());
    Ok(())
}

#[test]
fn an_external_prerequisite_change_reaches_all_dependents() -> Result<()> {
    let mut next = fixture();
    next.add("cook", &[], &[], &["SDK"]);
    let report = impact(fixture(), next)?;
    assert_eq!(report["affected"], json!(["cook", "kit", "player"]));
    assert_eq!(report["changes"], json!([]));
    Ok(())
}

#[test]
fn recipes_reject_cycles_unknown_edges_and_duplicate_ids() -> Result<()> {
    assert!(fixture().recipes(br#"[{"id":"x"},{"id":"x"}]"#).is_err());
    assert!(fixture().recipes(br#"[{"id":"x","typo":[]}]"#).is_err());
    for edge in ["kit", "missing"] {
        let mut graph = fixture();
        graph.add("cook", &[], &[edge], &[]);
        assert!(graph.owners().is_err());
    }
    let mut graph = fixture();
    graph.recipes(br#"[{"id":"output","inputs":["removed.json"]}]"#)?;
    assert!(graph.unmatched_patterns.contains("output removed.json"));
    Ok(())
}

fn recipe_fixture<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<Inventory> {
    let mut graph = Inventory::default();
    let recipes: Vec<Recipe> = serde_json::from_slice(include_bytes!("../products.json"))?;
    for recipe in recipes {
        for id in std::iter::once(&recipe.id).chain(&recipe.needs) {
            if id.starts_with("crate:") || id.starts_with("checks:") {
                graph.add(id, &[], &[], &[]);
            }
        }
    }
    for name in names {
        graph.files.insert(name.into(), String::new());
    }
    graph.recipes(include_bytes!("../products.json"))?;
    Ok(graph)
}

#[test]
fn verification_suites_keep_foreign_inputs_without_adding_them_to_the_player() -> Result<()> {
    let cases = [
        (
            "checks:formats/expedition",
            "viewer/bellback/examples/low-tide/campaign.json",
        ),
        (
            "checks:formats/expedition",
            "viewer/bellback/examples/trail.json",
        ),
        ("checks:tools/assets", "tools/forest-shaders/Cargo.lock"),
        ("checks:action", "action/package/servercore.txt"),
        ("checks:viewer", "docs/forest-pack.md"),
        (
            "crate:tools/forest-compat",
            "viewer/src/forest_pack/directory.rs",
        ),
        (
            "crate:tools/forest-compat",
            "viewer/examples/forest_shadow/depth.rs",
        ),
        (
            "crate:tools/forest-shaders",
            "viewer/src/expedition/wind.wgsl",
        ),
        ("crate:rhi/d3d12", "tools/forest-compat/Cargo.lock"),
    ];
    let graph = || recipe_fixture(cases.iter().map(|&(_, file)| file));
    for (target, path) in cases {
        let files = inputs(graph()?, target)?;
        assert!(files["files"].get(path).is_some(), "{target} needs {path}");
        let mut changed = graph()?;
        changed.files.insert(path.into(), digest(b"updated"));
        let report = impact(graph()?, changed)?;
        let affected = report["affected"].as_array().unwrap();
        assert!(
            affected.iter().any(|id| id == target),
            "{path} misses {target}"
        );
        if let Some(dir) = target.strip_prefix("checks:") {
            let product = format!("crate:{dir}");
            assert!(
                !affected.iter().any(|id| id == &product),
                "{path} leaked to {product}"
            );
        }
    }
    Ok(())
}

#[test]
fn package_credits_and_shader_dependencies_are_independent_of_cargo() -> Result<()> {
    let graph = recipe_fixture([
        "docs/forest-pack.md",
        "docs/passage-kit.md",
        "docs/contact-results.json",
        "viewer/src/expedition/wind.wgsl",
        "rhi/d3d12/src/stage/stage.hlsl",
        "rules/combat/movement",
        "viewer/bellback/examples/trail.json",
    ])?;
    let map = graph.owners()?;
    assert!(map["docs/forest-pack.md"].contains("kit:fir-creek"));
    assert!(map["docs/passage-kit.md"].contains("kit:passage"));
    assert!(map["docs/contact-results.json"].contains("checks:tools/check"));
    assert!(map["viewer/src/expedition/wind.wgsl"].contains("shader:forest"));
    assert!(map["rhi/d3d12/src/stage/stage.hlsl"].contains("shader:stage"));
    assert!(map["rules/combat/movement"].contains("proof:combat"));
    let camera = &map["viewer/bellback/examples/trail.json"];
    for product in [
        "generated:scene.tvv",
        "kit:bellback",
        "kit:expedition",
        "kit:passage",
        "generated:portable-game",
    ] {
        assert!(camera.contains(product));
    }
    assert!(!camera.contains("generated:journey.tvx"));
    Ok(())
}

#[test]
fn independent_observation_catches_a_missing_edge_and_stale_bytes() -> Result<()> {
    let mut graph = fixture();
    let mut build = capture::Capture {
        product: "taktvale-strike".into(),
        ..Default::default()
    };
    for path in [
        "toolchain.lock",
        "tools/strikes/Cargo.toml",
        "tools/strikes/Cargo.lock",
        "tools/strikes/src/main.rs",
    ] {
        graph.files.insert(path.into(), String::new());
        build.inputs.insert(path.into(), String::new());
        graph.add("crate:tools/strikes", &[path], &[], &[]);
    }
    build.packages.push(json!({"target":"taktvale-strike"}));
    build.bin_inputs.insert("tools/strikes/src/main.rs".into());
    build.inputs.insert("cooker.rs".into(), "stale".into());
    let report = audit(graph, build)?;
    assert_eq!(report["ok"], false);
    assert_eq!(report["stale"], json!(["cooker.rs"]));
    assert_eq!(report["undeclared"], json!(["cooker.rs"]));
    assert_eq!(report["skip_checks"], false);
    Ok(())
}

#[test]
fn older_snapshots_report_missing_roots_but_a_reviewed_graph_rejects_them() -> Result<()> {
    let data = br#"[{"id":"kit:camp","needs":["crate:later"]}]"#;
    assert!(Inventory::default().recipes(data).is_err());
    let mut archive = Inventory {
        embedded_recipes: true,
        ..Default::default()
    };
    archive.recipes(data)?;
    archive.owners()?;
    assert!(archive.unmatched_patterns.contains("missing crate:later"));
    Ok(())
}

#[test]
fn mixed_sources_cannot_hide_a_missing_generator_edge() -> Result<()> {
    let mut graph = Inventory::default();
    let mut build = capture::Capture {
        product: "taktvale".into(),
        ..Default::default()
    };
    let json = "action/src/hunt/bellback.physics.json";
    for input in [json, "action/build.rs", "physics/compound/src/cook.rs"] {
        graph.files.insert(input.into(), digest(b"sample"));
        build.inputs.insert(input.into(), digest(b"sample"));
    }
    graph.add(
        "generated:bellback.tvcp",
        &["action/build.rs", "physics/compound/src/cook.rs"],
        &[],
        &[],
    );
    graph.add("crate:action", &[json], &["generated:bellback.tvcp"], &[]);
    let result = audit(graph, build)?;
    assert_eq!(
        result["undeclared"],
        json!([format!("{json} -> generated:bellback.tvcp")])
    );
    Ok(())
}
