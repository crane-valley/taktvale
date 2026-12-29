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
fn protected_rehearsal_tracks_the_project_test() -> Result<()> {
    let test = "viewer/timber-crossing/tests/project.rs";
    let mut graph = recipe_fixture([test])?;
    graph.add("checks:viewer/timber-crossing", &[test], &[], &[]);
    assert!(graph.owners()?[test].contains("workflow:protected-crossing"));
    Ok(())
}

#[test]
fn generated_materials_are_an_offline_pack_input() -> Result<()> {
    let graph = recipe_fixture([])?;
    let affected = graph.dependents(&Names::from(["crate:materials/procedural".into()]));
    assert!(affected.contains("generated:fir-creek.tvf"));
    assert!(affected.contains("generated:fir-creek.tvfc"));
    assert!(!affected.contains("crate:viewer/fir-creek"));
    Ok(())
}

#[test]
fn resolving_example_dependencies_only_adds_their_manifests() -> Result<()> {
    let mut graph = Inventory::default();
    let manifests = ["action/Cargo.toml", "physics/compound/Cargo.toml"];
    let code = ["action/src/hunt.rs", "physics/compound/src/lib.rs"];
    for path in manifests.into_iter().chain(code) {
        graph.files.insert(path.into(), digest(b"source"));
    }
    let player = "crate:viewer/ridgewater";
    graph.add(player, &[], &[], &[]);
    graph.add("checks:viewer/ridgewater", &[], &["crate:action"], &[]);
    graph.add(
        "crate:action",
        &["action/"],
        &["crate:physics/compound"],
        &[],
    );
    graph.add("crate:physics/compound", &["physics/compound/"], &[], &[]);
    graph.resolution_manifests(player, "crate:action".into());
    let owners = graph.owners()?;
    for path in manifests {
        assert!(owners[path].contains(player));
    }
    for path in code {
        assert!(!owners[path].contains(player));
        assert!(owners[path].contains("checks:viewer/ridgewater"));
    }
    Ok(())
}

#[test]
fn isolated_builds_report_undeclared_resolution_inputs() -> Result<()> {
    let mut graph = Inventory::default();
    let file = "action/Cargo.toml";
    let hash = digest(b"manifest");
    graph.files.insert(file.into(), hash.clone());
    graph.add("crate:viewer/ridgewater", &[], &[], &[]);
    let build = capture::Capture {
        product: "taktvale-ridgewater".into(),
        isolated_inputs: Some(Files::from([(file.into(), hash)])),
        ..Default::default()
    };
    let result = audit(graph, build)?;
    assert_eq!(result["undeclared"], json!([file]));
    Ok(())
}

#[test]
fn verification_suites_keep_foreign_inputs_without_adding_them_to_the_player() -> Result<()> {
    let cases = [
        (
            "checks:formats/expedition",
            "action/tests/frame_schema/published/emberford.json",
        ),
        (
            "checks:formats/expedition",
            "action/tests/frame_schema/published/hearthstead.json",
        ),
        (
            "checks:formats/expedition",
            "viewer/bellback/examples/low-tide/campaign.json",
        ),
        (
            "checks:formats/expedition",
            "viewer/bellback/examples/trail.json",
        ),
        ("checks:tools/check", "docs/workflow-edits.json"),
        ("checks:tools/check", "action/examples/emberford.json"),
        ("checks:tools/check", "action/examples/hearthstead.json"),
        ("checks:tools/check", "viewer/bellback/examples/trail.json"),
        ("checks:tools/check", "viewer/cameras/hearthstead.json"),
        (
            "workflow:protected-crossing",
            "action/examples/timber-crossing.json",
        ),
        ("workflow:protected-crossing", "THIRD_PARTY_NOTICES.md"),
        ("workflow:projects", "docs/workflow-edits.json"),
        ("workflow:projects", "action/examples/emberford.json"),
        ("workflow:projects", "action/examples/hearthstead.json"),
        ("workflow:projects", "viewer/bellback/examples/trail.json"),
        ("workflow:projects", "viewer/cameras/hearthstead.json"),
        ("workflow:projects", "action/observer/Cargo.toml"),
        ("workflow:projects", "action/observer/Cargo.lock"),
        ("workflow:projects", "viewer/ridgewater/Cargo.toml"),
        ("workflow:projects", "viewer/ridgewater/Cargo.lock"),
        (
            "checks:localization",
            "viewer/src/player_services/common.tsv",
        ),
        ("checks:localization", "viewer/bellback/src/hud/strings.tsv"),
        ("checks:localization", "viewer/bellback/src/hud/story.tsv"),
        (
            "checks:localization",
            "viewer/bellback/src/hud/dialogue.tsv",
        ),
        (
            "checks:localization",
            "viewer/src/expedition/camp/dialogue.tsv",
        ),
        (
            "checks:localization",
            "viewer/src/expedition/camp/strings.tsv",
        ),
        ("checks:tools/assets", "tools/forest-shaders/Cargo.lock"),
        ("checks:tools/assets", "action/Cargo.lock"),
        ("checks:tools/assets", "viewer/mesh-codec/Cargo.lock"),
        (
            "checks:formats/pack",
            "action/examples/timber-crossing.json",
        ),
        ("checks:formats/pack", "viewer/timber-crossing/scene.json"),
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
fn generated_wire_code_is_only_required_for_products_using_the_suite() -> Result<()> {
    let graph = recipe_fixture(["action/build.rs", region::SCHEMA, region::GENERATOR])?;
    let owners = graph.owners()?;
    for path in ["action/build.rs", region::SCHEMA, region::GENERATOR] {
        assert!(owners[path].contains("generated:frames.rs"));
        assert!(owners[path].contains("crate:action"));
        for product in [
            "crate:action/settlement",
            "crate:action/expedition",
            "crate:action/observer",
        ] {
            assert!(!owners[path].contains(product));
        }
    }
    let mut build = capture::Capture {
        product: "taktvale".into(),
        ..Default::default()
    };
    for path in ["action/build.rs", region::SCHEMA, region::GENERATOR] {
        build.inputs.insert(path.into(), graph.files[path].clone());
    }
    let report = audit(graph, build)?;
    assert!(
        report["missing"]
            .as_array()
            .unwrap()
            .contains(&json!("generated:frames.rs"))
    );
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
        "rules/consensus/proofs/Agreement.antt",
        "tests/consensus/src/main.rt",
        "viewer/bellback/examples/trail.json",
    ])?;
    let map = graph.owners()?;
    assert!(map["docs/forest-pack.md"].contains("kit:fir-creek"));
    assert!(map["docs/passage-kit.md"].contains("kit:passage"));
    assert!(map["docs/contact-results.json"].contains("checks:tools/check"));
    assert!(map["viewer/src/expedition/wind.wgsl"].contains("shader:forest"));
    assert!(map["rhi/d3d12/src/stage/stage.hlsl"].contains("shader:stage"));
    assert!(map["rules/combat/movement"].contains("proof:combat"));
    for path in [
        "rules/consensus/proofs/Agreement.antt",
        "tests/consensus/src/main.rt",
    ] {
        assert!(map[path].contains("proof:consensus"));
        assert!(!map[path].contains("proof:combat"));
    }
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
fn isolation_discloses_missing_stale_and_extra_files() -> Result<()> {
    let mut graph = fixture();
    let mut c = capture::Capture {
        product: "taktvale-settlement-check".into(),
        ..Default::default()
    };
    for path in [
        "toolchain.lock",
        "action/settlement/Cargo.toml",
        "action/settlement/Cargo.lock",
        "action/src/settlement_check.rs",
        "action/src/camp.rs",
        "action/src/scenario/project/settlement.rs",
        "action/src/scenario/project/replay.rs",
    ] {
        graph.files.insert(path.into(), digest(path.as_bytes()));
        c.inputs.insert(path.into(), digest(path.as_bytes()));
        graph.add("crate:action/settlement", &[path], &[], &[]);
    }
    c.packages
        .push(json!({"target":"taktvale-settlement-check"}));
    c.bin_inputs.insert("action/src/settlement_check.rs".into());
    let mut staged = c.inputs.clone();
    staged.remove("action/src/camp.rs");
    staged.insert("toolchain.lock".into(), "stale".into());
    staged.insert("extra.md".into(), digest(b"extra.md"));
    c.isolated_inputs = Some(staged);
    let report = audit(graph, c)?;
    assert_eq!(report["ok"], false);
    assert_eq!(
        report["missing"],
        json!(["isolation input action/src/camp.rs"])
    );
    assert_eq!(report["stale"], json!(["toolchain.lock"]));
    assert_eq!(report["forbidden"], json!(["isolation input extra.md"]));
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

#[test]
fn a_headless_entry_cannot_replace_a_whole_game_or_skip_a_rule() -> Result<()> {
    let script = "action/src/hunt/cook.rs";
    let body = "action/src/hunt/bellback.physics.json";
    let shared = "action/src/scenario/project/replay.rs";
    let camp = "action/src/camp/economy.rs";
    let trip = "action/src/frontier/field.rs";
    let rules = "action/src/hunt/strike.rs";
    let wildlife = "action/src/wilds/herd.rs";
    let paths = [
        script,
        body,
        shared,
        camp,
        trip,
        rules,
        wildlife,
        "action/build.rs",
        "action/src/frontier/world/handoff.rs",
    ];
    let graph = recipe_fixture(paths)?;
    let consumers = graph.owners()?;
    for (name, present, absent) in [
        (
            "crate:action/settlement",
            &[shared, camp][..],
            &[trip, rules, wildlife, script, body][..],
        ),
        (
            "crate:action/expedition",
            &[shared, trip, rules, wildlife, script, body][..],
            &[
                camp,
                "action/build.rs",
                "action/src/frontier/world/handoff.rs",
            ][..],
        ),
        (
            "crate:action/observer",
            &[wildlife][..],
            &[trip, rules, shared, camp][..],
        ),
    ] {
        for path in present {
            assert!(consumers[*path].contains(name), "{name} needs {path}");
        }
        for path in absent {
            assert!(
                !consumers.get(*path).is_some_and(|set| set.contains(name)),
                "{name} acquired {path}"
            );
        }
    }
    let mut captured = capture::Capture::default();
    captured
        .inputs
        .insert("viewer/art/bellback.tvr".into(), String::new());
    captured.compiled.insert("action".into(), Names::new());
    let (missing, unexpected) = boundary(&captured, "viewer/ridgewater");
    assert!(missing.contains("viewer/art/warden.tvr"));
    assert!(unexpected.contains("viewer/art/bellback.tvr"));
    assert!(unexpected.contains("action"));
    let (missing, unexpected) = boundary(&captured, "action/expedition");
    assert!(missing.contains("action/src/hunt.rs"));
    assert!(unexpected.contains("viewer/art/bellback.tvr"));
    Ok(())
}

#[test]
fn camera_and_observation_depend_on_the_view_but_not_the_encounter() -> Result<()> {
    let rig = "viewer/src/rig_data.rs";
    let camera = "viewer/src/expedition/math.rs";
    let player = "viewer/art/warden.tvr";
    let beast = "viewer/art/bellback.tvr";
    let actors = "viewer/src/expedition/wilds/fauna.rs";
    let shader = "viewer/src/expedition/rig.wgsl";
    let mut graph = recipe_fixture([rig, camera, player, beast, actors, shader])?;
    // These edges normally come from Cargo metadata.
    graph.add(
        "crate:viewer/ridgewater",
        &[],
        &["crate:viewer/presentation"],
        &[],
    );
    graph.add(
        "crate:viewer/bellback",
        &[],
        &["crate:viewer/presentation"],
        &[],
    );
    let owners = graph.owners()?;
    for path in [rig, camera, player, actors] {
        assert!(owners[path].contains("crate:viewer/ridgewater"));
        assert!(owners[path].contains("crate:viewer/bellback"));
    }
    for path in [beast, shader] {
        assert!(owners[path].contains("crate:viewer/bellback"));
        assert!(!owners[path].contains("crate:viewer/ridgewater"));
        assert!(!owners[path].contains("crate:viewer/presentation"));
    }
    Ok(())
}

#[test]
fn imported_host_code_cannot_hide_in_a_reader() {
    for dir in [
        "action/settlement",
        "action/expedition",
        "viewer/ridgewater",
    ] {
        let mut c = capture::Capture::default();
        let mut banned = vec![
            "action/src/artifact.rs",
            "action/src/party/client.rs",
            "action/src/mcp.rs",
            "action/src/mcp/tools.rs",
            "action/src/project.rs",
            "action/src/project/write.rs",
            "action/src/scenario/project/store.rs",
            "action/src/bin/host.rs",
        ];
        match dir {
            "action/expedition" => banned.extend([
                "action/src/frontier/campaign.rs",
                "action/src/frontier/contact.rs",
                "action/src/wilds/feed.rs",
                "action/src/wilds/hike.rs",
                "action/src/wilds/sleep.rs",
            ]),
            "action/settlement" => banned.push("action/src/camp/store.rs"),
            _ => banned.extend([
                "action/src/wilds/network/socket.rs",
                "viewer/src/expedition/rig.wgsl",
            ]),
        }
        for path in &banned {
            c.inputs.insert(path.to_string(), String::new());
        }
        c.inputs
            .insert("action/src/mcp/message.rs".into(), String::new());
        let (_, found) = boundary(&c, dir);
        assert_eq!(
            found,
            banned.into_iter().map(String::from).collect(),
            "{dir}"
        );
    }
}
