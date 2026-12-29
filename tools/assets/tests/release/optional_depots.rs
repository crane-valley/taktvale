use super::{EXPANSION, LANGUAGE, Temp, base, call, inventory, plan, profile, write};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_pack::release::publish;

pub(super) fn layout() -> Value {
    json!({"version":1,"app":100,"game":9,"target":3,"primary":101,
        "depots":[{"id":101,"groups":[1]}],"isolate_base":true,
        "optional":[{"kind":"expansion","id":5,"depot":102},{"kind":"language","id":5,"depot":103}]})
}

pub(super) fn scripts(policy: &Path, spec: &Path, root: &Path, key: &[u8; 32]) -> Result<Value> {
    let invoke =
        |op: &str, mode: &str| call(op, &[policy, spec, root, Path::new(mode)], &[key], true);
    invoke("prepare-depots", "preview")?;
    let result = invoke("prepare-depots", "candidate")?;
    assert_eq!(invoke("check-depots", "candidate")?, result);
    Ok(result)
}

#[test]
fn signed_optional_content_at_the_route_limit() -> Result<()> {
    let tmp = Temp::new("optional limit")?;
    let root = &tmp.0;
    let seed = publish::random_key()?;
    let key = publish::random_key()?;
    base(root, &seed, &key)?;
    let main = root.join("base.json");
    let game = root.join("base");
    let install = game.join("Taktvale");
    let spec = root.join("routes.json");
    let mut routes = layout();
    routes["optional"] = json!([]);
    write(&spec, &routes)?;
    let empty = root.join("empty");
    fs::create_dir_all(empty.join("Taktvale"))?;
    for entry in fs::read_dir(&install)? {
        let entry = entry?;
        fs::copy(entry.path(), empty.join("Taktvale").join(entry.file_name()))?;
    }
    assert_eq!(scripts(&main, &spec, &empty, &key)?["optional_depots"], 0);
    let preview = Path::new("preview");
    let candidate = Path::new("candidate");
    let build = |mode: &Path, ok| call("prepare-depots", &[&main, &spec, &game, mode], &[&key], ok);
    let mut full = routes.clone();
    full["optional"] = json!(
        (1..=1024)
            .map(|id| json!({"id":id,"kind":"expansion","depot":id+200}))
            .collect::<Vec<_>>()
    );
    write(&spec, &full)?;
    let before = build(preview, true)?;
    assert_eq!(before["optional_depots"], 1024);
    write(&spec, &routes)?;
    build(candidate, false)?;
    ensure!(!game.join("depot-candidate").exists());
    write(&spec, &full)?;
    let ready = build(candidate, true)?;
    assert_eq!(before["layout_blake3_256"], ready["layout_blake3_256"]);
    let authority = publish::random_key()?;
    let policy = root.join("signed.json");
    let recipe = root.join("plan.json");
    let data = root.join("signed");
    write(&policy, &profile(1, &authority, "signed")?)?;
    write(&recipe, &plan(root, "expansion")?)?;
    call(
        "package-addon",
        &[&main, &install, &policy, &recipe, &data],
        &[&authority],
        true,
    )?;
    let run = |op: &str, current: &Path, root: &Path, mode: &Path, ok| {
        call(
            op,
            &[
                &main,
                &spec,
                &game,
                current,
                Path::new("expansion"),
                Path::new("5"),
                root,
                mode,
            ],
            &[],
            ok,
        )
    };
    for nested in [game.as_path(), install.as_path(), root.as_path()] {
        let denied = run("prepare-addon-depot", &policy, nested, preview, false)?;
        assert!(denied["cause"].as_str().unwrap().contains("disjoint"));
    }
    let script = game.join("depot-preview/app_build_100.vdf");
    let original = fs::read(&script)?;
    fs::write(&script, "invalid")?;
    run("prepare-addon-depot", &policy, &data, preview, false)?;
    fs::write(&script, original)?;
    let prepare = |current: &Path, root: &Path| -> Result<Value> {
        let stage = |mode: &Path| -> Result<Value> {
            let receipt = run("prepare-addon-depot", current, root, mode, true)?;
            assert_eq!(receipt["depots"][0]["id"], 205);
            assert_eq!(
                run("check-addon-depot", current, root, mode, true)?,
                receipt
            );
            Ok(receipt)
        };
        stage(preview)?;
        stage(candidate)
    };
    let first = prepare(&policy, &data)?;
    let second = root.join("signed-next.json");
    let revised = root.join("signed-next");
    write(&second, &profile(2, &authority, "signed")?)?;
    let published = call(
        "package-addon",
        &[
            &main,
            &install,
            &second,
            &recipe,
            Path::new("--previous"),
            Path::new("1"),
            &data.join(EXPANSION),
            &revised,
        ],
        &[&authority],
        true,
    )?;
    let last = prepare(&second, &revised)?;
    let record = root.join("signed-observation.json");
    write(
        &record,
        &super::super::delivery::addon_fixture(&ready, &first, &last),
    )?;
    let checked = call(
        "check-addon-delivery",
        &[
            &main,
            &spec,
            &game,
            Path::new("expansion"),
            Path::new("5"),
            &policy,
            &data,
            &second,
            &revised,
            &record,
        ],
        &[],
        true,
    )?;
    assert_eq!(checked["changed_depots"], json!([205]));
    assert_eq!(checked["local_update"]["files"], json!(["catalog.tvset"]));
    assert_eq!(
        checked["local_update"]["bytes"],
        published["update"]["bytes"]
    );
    Ok(())
}

#[test]
fn optional_depots_bind_both_catalogs_and_use_disjoint_directories() -> Result<()> {
    let tmp = Temp::new("optional routes")?;
    let root = &tmp.0;
    let seed = publish::random_key()?;
    let key = publish::random_key()?;
    base(root, &seed, &key)?;
    let main = root.join("base.json");
    let game = root.join("base");
    let route = root.join("layout.json");
    let extra = root.join("extra.json");
    let spec = root.join("plan.json");
    let release = root.join("expansion");
    let authority = publish::random_key()?;
    let content = publish::random_key()?;
    write(&extra, &profile(1, &authority, "encrypted")?)?;
    write(&spec, &plan(root, "expansion")?)?;
    let install = game.join("Taktvale");
    let issued = call(
        "package-addon",
        &[&main, &install, &extra, &spec, &release],
        &[&authority, &content],
        true,
    )?;
    let data = release.join(EXPANSION);
    let before = inventory(&data)?;
    let prepare = "prepare-addon-depot";
    let check = "check-addon-depot";
    let preview = Path::new("preview");
    let candidate = Path::new("candidate");
    let invoke = |op: &str, kind: &str, id: &str, mode: &Path, k: &[u8; 32], ok| {
        call(
            op,
            &[
                &main,
                &route,
                &game,
                &extra,
                Path::new(kind),
                Path::new(id),
                &release,
                mode,
            ],
            &[k],
            ok,
        )
    };
    let run = |op: &str, mode: &Path, ok| invoke(op, "expansion", "5", mode, &content, ok);
    let mut legacy = layout();
    legacy.as_object_mut().unwrap().remove("isolate_base");
    legacy.as_object_mut().unwrap().remove("optional");
    let mut missing = layout();
    missing["isolate_base"] = json!(false);
    write(&route, &missing)?;
    call(
        "prepare-depots",
        &[&main, &route, &game, preview],
        &[&key],
        false,
    )?;
    for (ptr, bad) in [
        ("/isolate_base", json!("true")),
        ("/optional", Value::Null),
        ("/optional/0", json!(["expansion", 5, 102])),
        (
            "/optional/0",
            json!({"kind":"language","id":7,"depot":102,"root":"*"}),
        ),
        ("/optional/0/kind", json!({"expansion":null})),
        ("/optional/0/kind", json!("base")),
        ("/optional/0/kind", json!("language")),
        ("/optional/0/id", json!(0)),
        ("/optional/0/depot", json!(0)),
        ("/optional/0/depot", json!(101)),
        ("/optional/0/depot", json!(103)),
    ] {
        let mut bad_route = layout();
        *bad_route.pointer_mut(ptr).unwrap() = bad;
        write(&route, &bad_route)?;
        call(
            "prepare-depots",
            &[&main, &route, &game, preview],
            &[&key],
            false,
        )?;
        ensure!(!game.join("depot-preview").exists());
    }
    let mut excess = layout();
    excess["optional"] = json!(
        (1..=1025)
            .map(|i| json!({"kind":"expansion","id":i,"depot":200+i}))
            .collect::<Vec<_>>()
    );
    write(&route, &excess)?;
    let denied = call(
        "prepare-depots",
        &[&main, &route, &game, preview],
        &[&key],
        false,
    )?;
    assert_eq!(denied["cause"], "too many optional depots");
    write(&route, &layout())?;
    run(prepare, preview, false)?;
    let base = scripts(&main, &route, &game, &key)?;
    assert_eq!(base["isolate_base"], true);
    assert_eq!(base["optional_depots"], 2);
    let mut reversed = layout();
    reversed["optional"].as_array_mut().unwrap().reverse();
    write(&route, &reversed)?;
    assert_eq!(
        call(
            "check-depots",
            &[&main, &route, &game, candidate],
            &[&key],
            true
        )?,
        base
    );
    for index in [0, 1] {
        let mut rerouted = layout();
        rerouted["optional"][index]["depot"] = json!(104);
        write(&route, &rerouted)?;
        call(
            "check-depots",
            &[&main, &route, &game, candidate],
            &[&key],
            false,
        )?;
        run(prepare, preview, false)?;
        ensure!(!release.join("depot-preview").exists());
    }
    write(&route, &layout())?;
    let base_script = game.join("depot-candidate/depot_build_101.vdf");
    let original = fs::read_to_string(&base_script)?;
    assert_eq!(original.matches("\"DepotPath\" \"Taktvale/\"").count(), 4);
    assert!(!original.contains(EXPANSION));
    fs::write(&base_script, "invalid")?;
    run(prepare, preview, false)?;
    fs::write(&base_script, &original)?;
    run(prepare, Path::new("live"), false)?;
    run(prepare, candidate, false)?;
    invoke(prepare, "language", "5", preview, &content, false)?;
    invoke(prepare, "expansion", "6", preview, &content, false)?;
    invoke(prepare, "expansion", "5", preview, &key, false)?;
    let pending = release.join("depot-preview");
    ensure!(!pending.exists());
    let report = run(prepare, preview, true)?;
    assert_eq!(report, run(check, preview, true)?);
    assert_eq!(report["uploaded"], false);
    assert_eq!(report["base_groups_verified"], false);
    assert_eq!(report["base_layout_blake3_256"], base["layout_blake3_256"]);
    assert_ne!(base["layout_blake3_256"], base["catalog_blake3_256"]);
    let layout_pin = base["layout_blake3_256"].as_str().unwrap();
    let player = if cfg!(windows) {
        "player.exe"
    } else {
        "player"
    };
    let base_pin = base["catalog_blake3_256"].as_str().unwrap();
    let input = format!(
        "TVSET001 isolated 100 {base_pin}\nfile 101 NOTICES.txt\nfile 101 catalog.tvset\nfile 101 group-00000001.tvseal\nfile 101 {player}\nroute expansion-00000005 102\nroute language-00000005 103\n"
    );
    assert_eq!(layout_pin, blake3::hash(input.as_bytes()).to_hex().as_str());
    let base_app = fs::read_to_string(game.join("depot-candidate/app_build_100.vdf"))?;
    assert!(base_app.contains(&format!("\"Desc\" \"Isolated 30 {layout_pin}\"")));
    assert!(base_app.contains("\"ContentRoot\" \"../Taktvale\""));
    assert!(!base_app.contains("depot_build_102") && !base_app.contains("depot_build_103"));
    let catalog = issued["catalog_blake3_256"].as_str().unwrap();
    let pin = blake3::hash(format!("TVADD001 {layout_pin} {catalog}").as_bytes());
    assert_eq!(report["layout_blake3_256"], pin.to_hex().as_str());
    assert_eq!(
        report["base_catalog_blake3_256"],
        base["catalog_blake3_256"]
    );
    assert_eq!(report["catalog_blake3_256"], issued["catalog_blake3_256"]);
    assert_eq!(report["install_bytes"], issued["install_bytes"]);
    assert_eq!(report["depots"][0]["bytes"], issued["install_bytes"]);
    assert_eq!(report["depots"][0]["id"], 102);
    let script = pending.join("depot_build_102.vdf");
    let mapping = fs::read_to_string(&script)?;
    assert_eq!(
        mapping
            .matches("\"DepotPath\" \"expansion-00000005/\"")
            .count(),
        5
    );
    for bad in ["player", "Taktvale", "*", "..", "update", "request.json"] {
        assert!(!mapping.contains(bad));
    }
    let app = fs::read_to_string(pending.join("app_build_100.vdf"))?;
    assert!(app.contains(&format!("Add-on 1 {pin}")));
    assert!(app.contains("\"ContentRoot\" \"../expansion-00000005\""));
    assert!(app.contains("\"Preview\" \"1\""));
    assert!(!app.contains("depot_build_101") && !app.contains("depot_build_103"));
    fs::write(&script, mapping.replace(EXPANSION, "."))?;
    run(check, preview, false)?;
    run(prepare, candidate, false)?;
    fs::write(&script, &mapping)?;
    let mut changed = layout();
    changed["optional"][0]["depot"] = json!(104);
    write(&route, &changed)?;
    run(prepare, candidate, false)?;
    write(&route, &layout())?;
    let ready = run(prepare, candidate, true)?;
    assert_eq!(ready["preview"], false);
    assert_eq!(ready, run(check, candidate, true)?);
    run(prepare, candidate, false)?;
    let generated = release.join("depot-candidate/app_build_100.vdf");
    let script = fs::read_to_string(&generated)?;
    assert_eq!(
        script,
        app.replace("\"Preview\" \"1\"", "\"Preview\" \"0\"")
    );
    assert_eq!(
        mapping,
        fs::read_to_string(release.join("depot-candidate/depot_build_102.vdf"))?
    );
    assert!(script.contains("\"Preview\" \"0\""));
    fs::write(&generated, app)?;
    run(check, candidate, false)?;
    fs::write(&generated, script)?;
    let group = data.join("group-00000001.tvseal");
    let bytes = fs::read(&group)?;
    let mut corrupt = bytes.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    fs::write(&group, corrupt)?;
    run(check, candidate, false)?;
    fs::write(&group, bytes)?;
    assert_eq!(inventory(&data)?, before);
    assert_eq!(ready, run(check, candidate, true)?);

    // Another compatible base can load the pack, but it cannot reuse a
    // preview prepared against the earlier release.
    let new_main = root.join("next.json");
    write(&new_main, &profile(31, &seed, "encrypted")?)?;
    let next = root.join("next");
    let package = |dest: &Path| {
        call(
            "package-release",
            &[&new_main, &root.join("base-plan.json"), dest],
            &[&seed, &key],
            true,
        )
    };
    package(&next)?;
    scripts(&new_main, &route, &next, &key)?;
    call(
        "check-addon",
        &[
            &new_main,
            &next.join("Taktvale"),
            &extra,
            Path::new("expansion"),
            Path::new("5"),
            &data,
        ],
        &[&content],
        true,
    )?;
    call(
        check,
        &[
            &new_main,
            &route,
            &next,
            &extra,
            Path::new("expansion"),
            Path::new("5"),
            &release,
            candidate,
        ],
        &[&content],
        false,
    )?;

    let flat = root.join("flat");
    package(&flat)?;
    let flat_plan = root.join("flat.json");
    write(&flat_plan, &legacy)?;
    let revision = scripts(&new_main, &flat_plan, &flat, &key)?;
    let denied = call(
        check,
        &[
            &new_main,
            &flat_plan,
            &flat,
            &extra,
            Path::new("expansion"),
            Path::new("5"),
            &release,
            candidate,
        ],
        &[&content],
        false,
    )?;
    assert_eq!(
        denied["cause"],
        "optional depots require an isolated base directory"
    );
    let record = root.join("record.json");
    write(&record, &super::super::delivery::fixture(&base, &revision))?;
    let rejected = call(
        "check-delivery",
        &[&main, &route, &game, &new_main, &flat_plan, &flat, &record],
        &[&key],
        false,
    )?;
    assert_eq!(
        rejected["cause"],
        "different app, installation layout or depot sets"
    );

    let other = root.join("other");
    package(&other)?;
    let other_plan = root.join("other.json");
    write(&other_plan, &changed)?;
    let revised = scripts(&new_main, &other_plan, &other, &key)?;
    write(&record, &super::super::delivery::fixture(&base, &revised))?;
    let denied = call(
        "check-delivery",
        &[
            &main,
            &route,
            &game,
            &new_main,
            &other_plan,
            &other,
            &record,
        ],
        &[&key],
        false,
    )?;
    assert_eq!(
        denied["cause"],
        "different app, installation layout or depot sets"
    );

    let lang = root.join("language");
    let vault = root.join("keys");
    let publishing = publish::random_key()?;
    let runtime = publish::random_key()?;
    call(
        "new-keyset",
        &[Path::new("9"), Path::new("3"), Path::new("1"), &vault],
        &[&publishing, &runtime],
        true,
    )?;
    write(&spec, &plan(root, "language")?)?;
    let trust = vault.join("authority.json");
    let profile = vault.join("profile.json");
    call(
        "with-keyset",
        &[
            &trust,
            &vault.join("publisher.tvkey"),
            Path::new("package-addon"),
            &main,
            &install,
            &profile,
            &spec,
            &lang,
        ],
        &[&publishing],
        true,
    )?;
    let managed = |op: &str, mode: &Path, envelope: &str, k: &[u8; 32], ok| {
        call(
            "with-keyset",
            &[
                &trust,
                &vault.join(envelope),
                Path::new(op),
                &main,
                &route,
                &game,
                &profile,
                Path::new("language"),
                Path::new("5"),
                &lang,
                mode,
            ],
            &[k],
            ok,
        )
    };
    fs::write(&base_script, "invalid")?;
    let wrong = managed(prepare, preview, "publisher.tvkey", &publishing, false)?;
    assert_eq!(wrong["cause"], "wrong envelope identity, role or length");
    fs::write(&base_script, &original)?;
    managed(prepare, preview, "runtime.tvkey", &runtime, true)?;
    let ready = managed(prepare, candidate, "runtime.tvkey", &runtime, true)?;
    assert_eq!(ready["depots"][0]["id"], 103);
    assert_eq!(ready["directory"], LANGUAGE);
    assert_eq!(
        ready,
        managed(check, candidate, "runtime.tvkey", &runtime, true)?
    );
    let map = fs::read_to_string(lang.join("depot-candidate/depot_build_103.vdf"))?;
    assert_eq!(
        map.matches("\"DepotPath\" \"language-00000005/\"").count(),
        5
    );
    assert_eq!(fs::read_to_string(&base_script)?, original);
    Ok(())
}
