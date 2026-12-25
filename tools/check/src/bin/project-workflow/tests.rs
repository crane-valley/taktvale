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
    assert_eq!(verified_kits(&checks, true)?, 8);
    assert!(verified_kits(&checks, false).is_err());
    checks["alder-reach"][3]["measurements"] = json!({});
    assert!(verified_kits(&checks, true).is_err());
    checks["emberford"] = json!([]);
    assert!(verified_kits(&checks, false).is_err());
    Ok(())
}

#[test]
fn the_selected_lens_and_orientation_must_reach_the_player() -> Result<()> {
    let camera = json!({"focal":1,"right":[0,0,1],"eye":[1,2,3]});
    let mut view = json!({"shots":[{"camera":{"azimuth":-90,"fov":90},"fov_y":90}]});
    products::check_camera(Emberford, &view, &camera)?;
    products::check_camera(Alder, &view, &camera)?;
    view["shots"][0]["camera"]["azimuth"] = json!(-89);
    view["shots"][0]["fov_y"] = json!(91);
    assert!(products::check_camera(Emberford, &view, &camera).is_err());
    assert!(products::check_camera(Alder, &view, &camera).is_err());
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
    fs::write(zip, b"stale")?;
    assert!(kits::verify_archive(tmp.path(), &receipt, &files).is_err());
    Ok(())
}
