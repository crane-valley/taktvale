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
fn workspace_members_share_resolution_inputs_but_keep_separate_sources() -> Result<()> {
    workspace_members("ws/")?;
    workspace_members("")
}

fn workspace_members(prefix: &str) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let mut graph = Inventory::default();
    let mut write = |name: &str, contents: &str| -> Result<()> {
        let file = root.join(name);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, contents)?;
        graph.files.insert(name.into(), digest(contents.as_bytes()));
        Ok(())
    };
    write(
        &format!("{prefix}Cargo.toml"),
        "[workspace]\nresolver='3'\nmembers=['a','b']\nexclude=['c','d']\n",
    )?;
    for name in ["a", "b", "c", "d"] {
        let dir = match name {
            "a" | "b" => format!("{prefix}{name}"),
            _ => name.to_string(),
        };
        let mut manifest = format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2024'\n");
        if name == "b" {
            let dep = if prefix.is_empty() { "../c" } else { "../../c" };
            manifest.push_str(&format!("[dependencies.c]\npath='{dep}'\n"));
        } else if name == "c" {
            manifest.push_str("[build-dependencies.d]\npath='../d'\n");
        }
        write(&format!("{dir}/Cargo.toml"), &manifest)?;
        write(&format!("{dir}/src/lib.rs"), "")?;
    }
    output(
        cargo()
            .current_dir(root.join(prefix))
            .args(["generate-lockfile", "--offline"]),
    )?;
    let lock = format!("{prefix}Cargo.lock");
    graph.files.insert(lock.clone(), hash(&root.join(&lock))?);
    graph.cargo(&root)?;
    let owners = graph.owners()?;
    for member in ["a", "b"] {
        let id = format!("crate:{prefix}{member}");
        for shared in ["Cargo.toml", "Cargo.lock", "a/Cargo.toml", "b/Cargo.toml"] {
            assert!(owners[&format!("{prefix}{shared}")].contains(&id));
        }
        assert!(owners[&format!("{prefix}{member}/src/lib.rs")].contains(&id));
    }
    assert!(!owners[&format!("{prefix}a/src/lib.rs")].contains(&format!("crate:{prefix}b")));
    for dependency in ["c", "d"] {
        let a = format!("crate:{prefix}a");
        let b = format!("crate:{prefix}b");
        assert!(owners[&format!("{dependency}/Cargo.toml")].contains(&a));
        let users = &owners[&format!("{dependency}/src/lib.rs")];
        assert!(users.contains(&b));
        assert!(!users.contains(&a));
    }
    graph.files.remove(&format!("{prefix}b/Cargo.toml"));
    assert!(graph.cargo(&root).is_err());
    Ok(())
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
fn resolving_example_dependencies_only_adds_their_manifests() -> Result<()> {
    let mut graph = Inventory::default();
    let manifests = [
        "action/expedition/Cargo.toml",
        "physics/compound/Cargo.toml",
    ];
    let code = [
        "action/expedition/src/hunt.rs",
        "physics/compound/src/lib.rs",
    ];
    for path in manifests.into_iter().chain(code) {
        graph.files.insert(path.into(), digest(b"source"));
    }
    let player = "crate:viewer/emberford";
    graph.add(player, &[], &[], &[]);
    graph.add(
        "checks:viewer/emberford",
        &[],
        &["crate:action/expedition"],
        &[],
    );
    graph.add(
        "crate:action/expedition",
        &["action/expedition/"],
        &["crate:physics/compound"],
        &[],
    );
    graph.add("crate:physics/compound", &["physics/compound/"], &[], &[]);
    graph.resolution_manifests(player, "crate:action/expedition".into());
    let owners = graph.owners()?;
    for path in manifests {
        assert!(owners[path].contains(player));
    }
    for path in code {
        assert!(!owners[path].contains(player));
        assert!(owners[path].contains("checks:viewer/emberford"));
    }
    Ok(())
}

#[test]
fn verification_suites_keep_foreign_inputs_without_adding_them_to_the_player() -> Result<()> {
    let cases = [
        ("checks:tools/check", "docs/workflow-edits.json"),
        (
            "checks:tools/check",
            "action/settlement/content/hearthstead.json",
        ),
        (
            "checks:tools/check",
            "viewer/alder-reach/cameras/hearthstead.json",
        ),
        ("workflow:projects", "docs/workflow-edits.json"),
        (
            "workflow:projects",
            "action/settlement/content/hearthstead.json",
        ),
        (
            "workflow:projects",
            "viewer/alder-reach/cameras/hearthstead.json",
        ),
        ("checks:localization", "viewer/player/src/words.tsv"),
        (
            "checks:localization",
            "viewer/alder-reach/src/client/camp/dialogue.tsv",
        ),
        (
            "checks:localization",
            "viewer/alder-reach/src/client/camp/strings.tsv",
        ),
        ("checks:tools/assets", "action/Cargo.lock"),
        ("checks:tools/assets", "formats/pack/Cargo.lock"),
        (
            "checks:formats/pack",
            "action/settlement/content/alder-reach.json",
        ),
        (
            "checks:formats/pack",
            "viewer/alder-reach/scenes/alder-fair.json",
        ),
        ("checks:action", "action/package/servercore.txt"),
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
fn cameras_and_shader_dependencies_are_independent_of_cargo() -> Result<()> {
    let camera = "viewer/alder-reach/cameras/hearthstead.json";
    let rig = "viewer/presentation/art/warden.tvr";
    let graph = recipe_fixture([
        "docs/contact-results.json",
        "viewer/player/shaders/world.hlsl",
        "rules/combat/movement",
        camera,
        rig,
    ])?;
    let map = graph.owners()?;
    assert!(map["docs/contact-results.json"].contains("checks:tools/check"));
    assert!(map["viewer/player/shaders/world.hlsl"].contains("generated:shaders"));
    assert!(map["rules/combat/movement"].contains("proof:combat"));
    assert!(map[camera].contains("kit:alder-reach"));
    assert!(!map[camera].contains("crate:viewer/alder-reach"));
    for player in [
        "crate:viewer/presentation",
        "crate:viewer/alder-reach",
        "crate:viewer/emberford",
    ] {
        assert!(map[rig].contains(player));
    }
    Ok(())
}

#[test]
fn independent_observation_catches_a_missing_edge_and_stale_bytes() -> Result<()> {
    let mut graph = fixture();
    let mut build = capture::Capture {
        product: "taktvale-settlement-check".into(),
        ..Default::default()
    };
    for path in [
        "toolchain.lock",
        "action/settlement/Cargo.toml",
        "action/Cargo.lock",
        "action/settlement/src/bin/check.rs",
    ] {
        graph.files.insert(path.into(), String::new());
        build.inputs.insert(path.into(), String::new());
        graph.add("crate:action/settlement", &[path], &[], &[]);
    }
    build
        .packages
        .push(json!({"target":"taktvale-settlement-check"}));
    build
        .bin_inputs
        .insert("action/settlement/src/bin/check.rs".into());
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
        product: "taktvale-expedition-check".into(),
        ..Default::default()
    };
    let json = "action/expedition/content/bellback.physics.json";
    let script = "action/expedition/build.rs";
    for input in [json, script, "physics/compound/src/cook.rs"] {
        graph.files.insert(input.into(), digest(b"sample"));
        build.inputs.insert(input.into(), digest(b"sample"));
    }
    build
        .compiled
        .insert("action/expedition".into(), Names::new());
    let cook = "generated:bellback.tvcp";
    graph.add(cook, &[script, "physics/compound/src/cook.rs"], &[], &[]);
    graph.add("crate:action/expedition", &[json], &[cook], &[]);
    let result = audit(graph, build)?;
    assert_eq!(result["undeclared"], json!([format!("{json} -> {cook}")]));
    Ok(())
}

#[test]
fn rule_digests_are_required_for_each_game_in_a_product_with_a_host() -> Result<()> {
    let digests = |product: &str, compiled: &[&str]| -> Result<Vec<String>> {
        let build = capture::Capture {
            product: product.into(),
            compiled: compiled
                .iter()
                .map(|dir| (dir.to_string(), Names::new()))
                .collect(),
            ..Default::default()
        };
        let report = audit(recipe_fixture([])?, build)?;
        let missing: Vec<String> = serde_json::from_value(report["missing"].clone())?;
        Ok(missing
            .into_iter()
            .filter(|name| name.ends_with("/rules.sha256"))
            .collect())
    };
    let (host, trip, camp) = ("action/host", "action/expedition", "action/settlement");
    assert_eq!(
        digests("taktvale", &[host, trip, camp])?,
        [
            "generated:expedition/rules.sha256",
            "generated:settlement/rules.sha256"
        ]
    );
    assert_eq!(
        digests("taktvale-alder", &[host, camp])?,
        ["generated:settlement/rules.sha256"]
    );
    assert!(digests("taktvale-settlement-check", &[camp])?.is_empty());
    Ok(())
}

#[test]
fn sources_of_another_game_or_a_host_cannot_hide_in_a_product() -> Result<()> {
    let (camp, trip) = (
        "action/settlement/src/economy.rs",
        "action/expedition/src/hunt.rs",
    );
    let body = "action/expedition/content/bellback.physics.json";
    let host = "action/host/src/publication.rs";
    let suite = "action/src/mcp.rs";
    let shared = "action/replay/src/replay.rs";
    let units = "action/space/src/units.rs";
    let art = "viewer/presentation/art/warden.tvr";
    for (product, banned) in [
        (
            "taktvale-settlement-check",
            &[body, trip, host, units, suite, art][..],
        ),
        ("taktvale-expedition-check", &[camp, host, suite, art]),
        ("taktvale-alder", &[body, trip, suite]),
        ("taktvale-emberford", &[camp, suite]),
        ("taktvale", &[art]),
    ] {
        let mut build = capture::Capture {
            product: product.into(),
            ..Default::default()
        };
        for path in [camp, trip, body, host, suite, shared, units, art] {
            build.inputs.insert(path.into(), String::new());
        }
        let report = audit(recipe_fixture([])?, build)?;
        let banned: Names = banned.iter().map(|path| path.to_string()).collect();
        assert_eq!(report["forbidden"], json!(banned), "{product}");
    }
    Ok(())
}
