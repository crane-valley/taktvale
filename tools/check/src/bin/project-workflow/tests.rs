use super::*;

#[test]
fn builds_and_evidence_must_stay_outside_the_checkout() -> Result<()> {
    use taktvale_check::workflow_paths;
    let tmp = tempfile::tempdir()?;
    let repo = tmp.path().join("repo");
    let scratch = tmp.path().join("scratch");
    let nested = repo.join("target");
    fs::create_dir_all(&nested)?;
    fs::create_dir(&scratch)?;
    let output = scratch.join("new evidence");
    workflow_paths(&repo, &scratch, &output)?;
    for root in [&repo, &nested] {
        assert!(workflow_paths(&repo, root, &output).is_err());
        assert!(workflow_paths(&repo, &scratch, &root.join("evidence")).is_err());
    }
    fs::create_dir(&output)?;
    assert!(workflow_paths(&repo, &scratch, &output).is_err());
    Ok(())
}

#[test]
fn a_blocked_probe_is_timed_out_and_reaped() -> Result<()> {
    use std::{process::Stdio, time::Duration};
    const BLOCK: &str = "TAKTVALE_TEST_BLOCK_PROBE";
    if env::var_os(BLOCK).is_some() {
        io::stdin().read_line(&mut String::new())?;
        return Ok(());
    }
    let mut child = runner::Client::start(
        Command::new(env::current_exe()?)
            .args(["--exact", "tests::a_blocked_probe_is_timed_out_and_reaped"])
            .env(BLOCK, "1"),
        Stdio::null(),
    )?;
    let error = child
        .wait_bounded(Duration::from_millis(200), "probe")
        .unwrap_err();
    assert!(error.to_string().contains("probe timed out"));
    assert!(child.0.try_wait()?.is_some_and(|status| !status.success()));
    Ok(())
}

#[test]
fn scoring_requires_both_installations_at_each_revision() -> Result<()> {
    let rows: Vec<_> = ["base", "camera", "rule", "undo"].map(|name| {
        json!({"case":name,"measurements":{"package":{"result":{"installed_checks":true}}}})
    }).into();
    let mut checks = json!({"emberford":rows,"alder-reach":rows});
    assert_eq!(verified_kits(&checks, true, None)?, 8);
    assert!(verified_kits(&checks, false, None).is_err());
    checks["alder-reach"][3]["measurements"] = json!({});
    assert!(verified_kits(&checks, true, None).is_err());
    checks["emberford"] = json!([]);
    assert!(verified_kits(&checks, false, None).is_err());
    Ok(())
}

#[test]
fn the_selected_lens_and_orientation_must_reach_the_player() -> Result<()> {
    let camera = json!({"focal":1,"right":[0,0,1],"eye":[1,2,3]});
    let mut view = json!({"shots":[{"camera":{"azimuth":-90,"fov":90},"fov_y":90}]});
    products::check_camera(Emberford, &view["shots"][0], &camera)?;
    products::check_camera(Alder, &view["shots"][0], &camera)?;
    view["shots"][0]["camera"]["azimuth"] = json!(-89);
    view["shots"][0]["fov_y"] = json!(91);
    assert!(products::check_camera(Emberford, &view["shots"][0], &camera).is_err());
    assert!(products::check_camera(Alder, &view["shots"][0], &camera).is_err());
    Ok(())
}

#[test]
fn stale_undo_cannot_select_modified_data() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let data = json!({"source":{"rule":1},"view":{"fov":40}});
    let id = revision(&data)?;
    let path = tmp.path().join(format!("{id}.json"));
    save(&path, &data)?;
    assert_eq!(select(tmp.path(), &id)?, data);
    fs::write(&path, format!("{data}\n"))?;
    assert!(select(tmp.path(), &id).is_err());
    fs::write(path, "{}")?;
    assert!(select(tmp.path(), &id).is_err());
    Ok(())
}

#[test]
fn edits_branch_from_the_same_revision_and_reject_drift() -> Result<()> {
    for (game, base) in [
        (
            Emberford,
            json!({"source":{"boss":{"moves":[{},{"damage":35}]}},
            "view":{"shots":[{"camera":{"azimuth":-95}}]}}),
        ),
        (
            Alder,
            json!({"source":{"map":{"recipes":{"hearth":[1]}}},"view":{"shots":[{"fov_y":38}]}}),
        ),
    ] {
        let camera = game.edit(&base, Change::Camera)?;
        let rule = game.edit(&base, Change::Rule)?;
        assert_eq!(base["source"], camera["source"]);
        assert_eq!(base["view"], rule["view"]);
        assert!(game.edit(&camera, Change::Camera).is_err());
        assert!(game.edit(&rule, Change::Rule).is_err());
        assert!(game.edit(&Value::Null, Change::Rule).is_err());
    }
    Ok(())
}

#[test]
fn a_camera_must_move_and_cannot_change_playback_or_recovery() -> Result<()> {
    let base = json!({"revision":"a","replay":{"trace":"1"},"recovery":{"tip":"1"},
        "products":{"common":{"file":"mission","blake3":"a"},"display":{"file":"scene","blake3":"a"},
            "camera":{"focal":2}}});
    let mut edit = base.clone();
    edit["revision"] = json!("b");
    edit["products"]["display"]["blake3"] = json!("b");
    assert!(compare(&base, &edit, Change::Camera).is_err());
    edit["products"]["camera"]["focal"] = json!(3);
    assert_eq!(compare(&base, &edit, Change::Camera)?, json!(["scene"]));
    for path in ["/replay/trace", "/recovery/tip", "/products/common/blake3"] {
        let mut broken = edit.clone();
        *broken.pointer_mut(path).unwrap() = json!("unexpected");
        assert!(compare(&base, &broken, Change::Camera).is_err());
    }
    let mut undo = base.clone();
    undo["diagnosis"] = json!({"unexpected":1});
    assert!(compare(&base, &undo, Change::Undo).is_err());
    Ok(())
}

#[test]
fn one_lost_ack_must_never_repeat_the_delivery() -> Result<()> {
    let mut offer = json!({"effects":{"acknowledgements":[{"index":37,"key":[2,1,12],"publish_delivery":false}],"statuses":["acknowledged"]},
        "selected":{"phase":"delivered_pending_ack","ordinal":56,"native":{
            "delivered_pending_ack":[{"request":{"id":[2,1,12]}}],"receivers":[1,12]}},
        "target":{"ordinal":57,"native":{"receivers":[1,12]}}});
    recovery::check_ack(&offer, false)?;
    offer["effects"]["acknowledgements"][0]["publish_delivery"] = json!(true);
    assert!(recovery::check_ack(&offer, false).is_err());
    offer["effects"]["acknowledgements"][0]["publish_delivery"] = json!(false);
    offer["target"]["native"]["receivers"][1] = json!(13);
    assert!(recovery::check_ack(&offer, false).is_err());
    Ok(())
}

#[test]
fn package_changes_must_match_the_entire_expected_set() -> Result<()> {
    let base = Files::from([
        ("cameras.json".into(), "old".into()),
        ("kit.json".into(), "old".into()),
        ("player.exe".into(), "old".into()),
    ]);
    let mut camera = base.clone();
    camera.insert("cameras.json".into(), "new".into());
    assert!(kits::compare(Alder, Change::Camera, &base, &camera).is_err());
    camera.insert("kit.json".into(), "new".into());
    kits::compare(Alder, Change::Camera, &base, &camera)?;
    assert!(kits::compare(Alder, Change::Rule, &base, &camera).is_err());
    assert!(kits::compare(Alder, Change::Undo, &base, &camera).is_err());
    camera.insert("player.exe".into(), "unrelated".into());
    assert!(kits::compare(Alder, Change::Camera, &base, &camera).is_err());
    camera.remove("player.exe");
    assert!(kits::compare(Alder, Change::Camera, &base, &camera).is_err());
    Ok(())
}

#[test]
fn a_missing_install_check_or_replaced_archive_fails() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dist = tmp.path().join("dist");
    fs::create_dir(&dist)?;
    let zip = dist.join("kit.zip");
    fs::write(&zip, b"fixture")?;
    let sum = hash(&zip)?;
    fs::write(dist.join("kit.zip.sha256"), format!("{sum}  kit.zip\n"))?;
    let files = Files::from([("player.exe".into(), "content".into())]);
    let mut receipt = json!({"target":"x86_64-pc-windows-msvc","format":1,"files":1,
        "archive":"kit.zip","sha256":sum});
    assert!(kits::verify_archive(tmp.path(), &receipt, &files).is_err());
    receipt["installed_checks"] = json!(true);
    kits::verify_archive(tmp.path(), &receipt, &files)?;
    let kit = tmp.path().join("Taktvale");
    fs::create_dir(&kit)?;
    fs::write(kit.join("player.exe"), b"one")?;
    save(&tmp.path().join("files.json"), &json!(inventory(&kit)?))?;
    receipt["directory"] = json!(tmp.path());
    kits::retained(tmp.path(), &receipt)?;
    fs::write(kit.join("player.exe"), b"two")?;
    assert!(kits::retained(tmp.path(), &receipt).is_err());
    fs::write(zip, b"stale")?;
    assert!(kits::verify_archive(tmp.path(), &receipt, &files).is_err());
    Ok(())
}

fn parse_edits(doc: &Value) -> Result<edits::Batch> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("edit request.json");
    save(&path, doc)?;
    edits::Batch::read(&path)
}

#[test]
fn a_batch_replaces_only_existing_fields_on_a_copy() -> Result<()> {
    let doc = json!({"version":1,"projects":[{"game":"alder-reach","changes":[
        {"path":"/view/shots/1/fov_y","from":37,"to":38.5},
        {"path":"/view/markers","from":false,"to":true},
        {"path":"/source/steps/0/kind","from":"one","to":"two"}
    ],"expect":{"kind":"input","boundary":4,"path":"/kind"}}]});
    let batch = parse_edits(&doc)?;
    let p = &batch.projects[0];
    let base = json!({"view":{"shots":[{},{"fov_y":37}],"markers":false},
        "source":{"steps":[{"kind":"one"}]}});
    let edited = p.apply(&base)?;
    assert_eq!(
        edited,
        json!({"view":{"shots":[{},{"fov_y":38.5}],"markers":true},
        "source":{"steps":[{"kind":"two"}]}})
    );
    assert_eq!(base["view"]["shots"][1]["fov_y"], 37);
    let mut stale = base.clone();
    stale["source"]["steps"][0]["kind"] = json!("other");
    assert!(p.apply(&stale).is_err());
    assert!(p.apply(&Value::Null).is_err());
    assert_eq!(
        schedule(Some(p)),
        [
            Change::Base,
            Change::Edited {
                source: true,
                view: true
            },
            Change::Undo
        ]
    );
    p.check_difference(&json!({"first_difference":{"kind":"input","boundary":4,"path":"/kind"}}))?;
    for (key, value) in [
        ("boundary", json!(5)),
        ("kind", json!("events")),
        ("path", json!("/other")),
    ] {
        let mut first = doc["projects"][0]["expect"].clone();
        first[key] = value;
        assert!(
            p.check_difference(&json!({"first_difference":first}))
                .is_err()
        );
    }
    p.check_cameras(
        &edited["view"],
        &json!([{}, {"focal": 2}]),
        |index, view| {
            assert_eq!(index, 1);
            assert_eq!(view["shots"][1]["fov_y"], 37);
            assert_eq!(view["markers"], true);
            Ok(json!({"focal": 1}))
        },
    )?;
    Ok(())
}

#[test]
fn a_source_control_keeps_every_other_edit_and_rejects_an_inert_field() -> Result<()> {
    let doc = json!({"version":1,"projects":[{"game":"alder-reach","changes":[
        {"path":"/source/a","from":1,"to":2},
        {"path":"/source/b","from":3,"to":4},
        {"path":"/view/title","from":"A","to":"B"}
    ]}]});
    let batch = parse_edits(&doc)?;
    let p = &batch.projects[0];
    let inputs = p.apply(&json!({"source":{"a":1,"b":3},"view":{"title":"A"}}))?;
    let changed = json!({"comparison":{"first_input_difference":{"boundary":1,"kind":"input","path":"/advance"}}});
    let map_only = json!({"comparison":{"first_state_difference":{"boundary":0,"kind":"state","path":"/map"}}});
    let mut controls = vec![];
    let error = p
        .check_sources(&inputs, &changed, |source| {
            controls.push(source.clone());
            Ok(if source["b"] == 3 {
                map_only.clone()
            } else {
                changed.clone()
            })
        })
        .unwrap_err();
    assert!(error.to_string().contains("/source/b"));
    let mut opaque = map_only.clone();
    opaque["expected"] = json!({"view":{"map":"a","state":"a","stock":5}});
    opaque["observed"] = json!({"view":{"map":"b","state":"b","stock":5}});
    for path in ["/map", "/wildlife", "/state", ""] {
        opaque["comparison"]["first_state_difference"]["path"] = json!(path);
        assert!(
            p.check_sources(&inputs, &changed, |_| Ok(opaque.clone()))
                .is_err()
        );
        let mut visible = opaque.clone();
        visible["observed"]["view"]["stock"] = json!(6);
        let evidence = p.check_sources(&inputs, &changed, |_| Ok(visible.clone()))?;
        assert_eq!(evidence["/source/b"]["visible_field_at_end"], "stock");
        assert!(evidence["/source/b"]["first"].is_null());
    }
    let invalid = p
        .check_sources(&inputs, &changed, |_| anyhow::bail!("invalid control"))
        .unwrap_err();
    assert!(invalid.to_string().contains("/source/a"));
    assert!(invalid.to_string().contains("whole /source object"));
    assert_eq!(invalid.root_cause().to_string(), "invalid control");
    assert_eq!(controls, [json!({"a":1,"b":4}), json!({"a":2,"b":3})]);
    let verified = p.check_sources(&inputs, &changed, |_| Ok(changed.clone()))?;
    assert_eq!(verified["/source/a"]["effect"], "replay_changed");
    assert_eq!(verified["/source/b"]["first"]["boundary"], 1);
    assert!(verified.get("/view/title").is_none());
    Ok(())
}

#[test]
fn an_event_expectation_can_pin_the_change_behind_a_map_difference() -> Result<()> {
    let event = json!({"boundary":71,"kind":"events","path":"/receipts/0/effect",
        "expected":"moved","observed":{"harvested":{"count":1,"item":"timber","source":120}}});
    let state = json!({"kind":"state","boundary":0,"path":"/map"});
    let mut doc = json!({"version":1,"projects":[{"game":"alder-reach","changes":[
        {"path":"/source/map/recipes/hearth/0","from":1,"to":2}
    ],"expect":state,"expect_event":event}]});
    let spec = parse_edits(&doc)?;
    let p = &spec.projects[0];
    let mut comparison = json!({"first_difference":state, "first_event_difference":event});
    p.check_difference(&comparison)?;
    comparison["first_event_difference"]["observed"]["harvested"]["count"] = json!(2);
    assert!(p.check_difference(&comparison).is_err());
    comparison["first_event_difference"] = Value::Null;
    assert!(p.check_difference(&comparison).is_err());
    let mut bad = doc.clone();
    bad["projects"][0]["expect_event"]["boundary"] = json!(0);
    assert!(parse_edits(&bad).is_err());
    bad = doc.clone();
    bad["projects"][0]["expect"]["kind"] = json!("input");
    assert!(parse_edits(&bad).is_err());
    doc["projects"][0]["expect_event"]
        .as_object_mut()
        .unwrap()
        .remove("expected");
    assert!(parse_edits(&doc).is_err());
    doc["projects"][0]["expect_event"] = state;
    assert!(parse_edits(&doc).is_err());
    Ok(())
}

#[test]
fn an_authored_brief_can_append_a_step_but_must_match_the_whole_baseline() -> Result<()> {
    let base = json!({"source":{"version":1,"steps":[{"advance":1}],"map":{"version":1}}});
    let mut doc = json!({"version":1,"projects":[{"game":"alder-reach","changes":[
        {"path":"/source","from":{"version":1,"steps":[{"advance":1}]},
            "to":{"version":1,"steps":[{"advance":1},{"advance":2}]}}
    ]}]});
    let spec = parse_edits(&doc)?;
    let project = &spec.projects[0];
    let next = project.apply(&base)?;
    assert_eq!(next["source"]["map"], base["source"]["map"]);
    assert_eq!(next["source"]["steps"][1]["advance"], 2);
    assert!(project.change().source());
    let proof = json!({"expected":{"position":{"boundary":1,"at_end":true}},
        "observed":{"position":{"boundary":2,"at_end":true}},"comparison":{"through":1}});
    let effects = project.check_sources(&next, &proof, |_| unreachable!())?;
    assert_eq!(effects["/source"]["observed_end"], 2);
    assert!(
        project
            .check_sources(&next, &json!({}), |_| unreachable!())
            .is_err()
    );
    let mut other = base.clone();
    other["source"]["steps"][0]["advance"] = json!(5);
    assert!(project.apply(&other).is_err());
    doc["projects"][0]["changes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"path":"/source/steps/0/advance","from":1,"to":2}));
    assert!(parse_edits(&doc).is_err());
    Ok(())
}

#[test]
fn duplicate_replacements_and_duplicate_nested_source_keys_are_rejected() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("edits.json");
    for replacement in [
        r#"{"path":"/source/n","from":1,"to":2,"to":3}"#,
        r#"{"path":"/source","from":{"n":1},"to":{"n":2,"n":3}}"#,
        r#"{"path":"/source","from":{"n":1},"to":{"n":2,"\u006e":3}}"#,
    ] {
        fs::write(
            &file,
            format!(
                r#"{{"version":1,"projects":[{{"game":"emberford","changes":[{replacement}]}}]}}"#
            ),
        )?;
        assert!(edits::Batch::read(&file).is_err());
    }
    Ok(())
}

#[test]
fn a_second_camera_change_cannot_hide_an_ignored_field() -> Result<()> {
    let batch = parse_edits(
        &json!({"version":1,"projects":[{"game":"alder-reach","changes":[
            {"path":"/view/shots/0/fov_y","from":42,"to":45},
            {"path":"/view/shots/0/roll","from":0,"to":1}
        ]}]}),
    )?;
    let view = json!({"shots":[{"fov_y":45,"roll":1}]});
    let camera = json!([{"focal":45}]);
    let error = batch.projects[0]
        .check_cameras(&view, &camera, |i, control| {
            Ok(json!({"focal":control["shots"][i]["fov_y"]}))
        })
        .unwrap_err();
    assert!(error.to_string().contains("/view/shots/0/roll"));
    Ok(())
}

#[test]
fn the_documented_request_still_applies_to_the_public_inputs() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let batch = edits::Batch::read(&root.join("docs/workflow-edits.json"))?;
    assert_eq!(batch.projects.len(), 2);
    for project in batch.projects {
        let inputs = project.game.inputs_from(&root)?;
        assert_ne!(project.apply(&inputs)?, inputs);
        assert!(project.change().source() && project.change().view());
    }
    Ok(())
}

#[test]
fn requests_are_bounded_and_unambiguous() -> Result<()> {
    let edit = json!({"path":"/view/height","from":900,"to":1000});
    let project = json!({"game":"emberford","changes":[edit]});
    let doc = json!({"version":1,"projects":[project]});
    let batch = parse_edits(&doc)?;
    assert_eq!(
        batch.projects[0].change(),
        Change::Edited {
            source: false,
            view: true
        }
    );
    for (path, value) in [
        ("/version", json!(2)),
        ("/projects", json!([])),
        ("/projects", json!([project, project])),
        ("/projects/0/game", json!("unlisted")),
        ("/projects/0/changes", json!([])),
        ("/projects/0/changes", json!([edit, edit])),
        (
            "/projects/0/changes",
            json!(
                (0..65)
                    .map(|i| json!({"path":format!("/view/{i}"),"from":0,"to":1}))
                    .collect::<Vec<_>>()
            ),
        ),
        ("/projects/0/changes/0/path", json!("/world/a")),
        ("/projects/0/changes/0/path", json!("/view/../a")),
        ("/projects/0/changes/0/path", json!("/source/")),
        ("/projects/0/changes/0/to", json!(900)),
        ("/projects/0/changes/0/to", json!(900.0)),
        ("/projects/0/changes/0/to", json!(true)),
        ("/projects/0/changes/0/to", json!(null)),
        ("/projects/0/changes/0/to", json!([1])),
        ("/projects/0/changes/0/to", json!({"a":2})),
    ] {
        let mut bad = doc.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(parse_edits(&bad).is_err(), "{path}");
    }
    let mut extra = doc.clone();
    extra["projects"][0]["expect"] = json!({"boundary":0,"kind":"state","path":"/value"});
    assert!(parse_edits(&extra).is_err());
    extra["projects"][0]["expect"] = Value::Null;
    assert!(parse_edits(&extra).is_err());
    extra = doc.clone();
    extra["projects"][0]["changes"][0]["allow"] = json!(["extra.exe"]);
    assert!(parse_edits(&extra).is_err());
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("bad.json");
    for bad in [
        format!("{doc}{}", " ".repeat(65536)),
        doc.to_string()
            .replace("\"version\":1", "\"version\":1,\"version\":1"),
        json!([1, [project]]).to_string(),
    ] {
        fs::write(&file, bad)?;
        assert!(edits::Batch::read(&file).is_err());
    }
    Ok(())
}

#[test]
fn combined_kit_deltas_require_the_union_and_nothing_else() -> Result<()> {
    let both = Change::Edited {
        source: true,
        view: true,
    };
    for (game, names) in [
        (
            Emberford,
            &[
                "journey.tvx",
                "scene.tvv",
                "scene.json",
                "Start.cmd",
                "Play.cmd",
                "kit.json",
            ][..],
        ),
        (Alder, &["settlement.json", "cameras.json", "kit.json"][..]),
    ] {
        let base: Files = names
            .iter()
            .copied()
            .chain(["player.exe"])
            .map(|name| (name.into(), "a".into()))
            .collect();
        let mut edited = base.clone();
        for &name in names {
            assert!(kits::compare(game, both, &base, &edited).is_err());
            edited.insert(name.into(), "b".into());
        }
        assert_eq!(
            kits::compare(game, both, &base, &edited)?.len(),
            names.len()
        );
        edited.insert("player.exe".into(), "c".into());
        assert!(kits::compare(game, both, &base, &edited).is_err());
    }
    Ok(())
}

#[test]
fn custom_reports_count_only_requested_installs_and_enforce_byte_exact_undo() -> Result<()> {
    let selected = parse_edits(
        &json!({"version":1,"projects":[{"game":"alder-reach","changes":[
            {"path":"/source/width","from":1,"to":2}
        ]}]}),
    )?;
    let rows = ["base", "edited", "undo"].map(|case| {
        json!({"case":case,
        "measurements":{"package":{"result":{"installed_checks":true}}}})
    });
    let mut checks = json!({"alder-reach":rows});
    assert_eq!(verified_kits(&checks, true, Some(&selected))?, 3);
    assert!(verified_kits(&checks, true, None).is_err());
    checks["alder-reach"][1]["measurements"]["package"]["result"]["installed_checks"] =
        json!(false);
    assert!(verified_kits(&checks, true, Some(&selected)).is_err());
    let base = Files::from([
        ("gone".into(), "a".into()),
        ("same".into(), "b".into()),
        ("moved".into(), "a".into()),
    ]);
    let edit = Files::from([
        ("new".into(), "a".into()),
        ("same".into(), "b".into()),
        ("moved".into(), "b".into()),
    ]);
    assert_eq!(
        edits::differences(&base, &edit, Change::Rule)?,
        json!(["gone", "moved", "new"])
    );
    assert!(edits::differences(&base, &edit, Change::Undo).is_err());
    assert_eq!(edits::differences(&base, &base, Change::Undo)?, json!([]));
    Ok(())
}

#[test]
fn inspect_must_reproduce_both_sides_of_the_first_change() -> Result<()> {
    for first in [
        json!({"boundary":0,"input_index":null,"kind":"state","path":"/hp","expected":3,"observed":4}),
        json!({"boundary":7,"input_index":6,"kind":"events","path":"/hits/0","expected":null,"observed":4}),
        json!({"boundary":7,"input_index":6,"kind":"input","path":"/step","expected":3,"observed":4}),
    ] {
        let n = first["boundary"].as_u64().unwrap();
        let mut at = json!({
            "comparison":{"through":n,"first_difference":first},
            "expected":{"view":{"hp":3},"transition":{"index":6,"input":{"step":3},"events":{"hits":[]}}},
            "observed":{"view":{"hp":4},"transition":{"index":6,"input":{"step":4},"events":{"hits":[4]}}}
        });
        replay::verify_named("first_difference", &first, &at, n)?;
        at["observed"] = at["expected"].clone();
        assert!(replay::verify_named("first_difference", &first, &at, n).is_err());
    }
    Ok(())
}

#[test]
fn interruption_requires_an_interior_delivery() -> Result<()> {
    let ack = json!({"ack":[1,2,9]});
    for inputs in [
        json!([]),
        json!([ack, {}]),
        json!([{}, ack]),
        json!([{}, {}, {}]),
    ] {
        assert!(recovery::delivery(&json!({"inputs":inputs})).is_err());
    }
    let barrier = recovery::delivery(&json!({"inputs":[{}, {}, ack, {}]}))?;
    assert!(matches!(barrier, recovery::Barrier::Delivery{at:2,key} if key == ack["ack"]));
    Ok(())
}
