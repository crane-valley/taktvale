//! Rehearse an isolated language update using a separate runtime envelope.
use super::super::delivery::addon_fixture;
use super::{
    LANGUAGE, Temp, base, call,
    depots::{layout, scripts},
    list, plan, write,
};
use anyhow::Result;
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_pack::release::publish;

#[test]
fn check_one_optional_download_with_a_fixed_base() -> Result<()> {
    let tmp = Temp::new("optional delivery")?;
    let root = &tmp.0;
    let seed = publish::random_key()?;
    let key = publish::random_key()?;
    base(root, &seed, &key)?;
    let main = root.join("base.json");
    let game = root.join("base");
    let install = game.join("Taktvale");
    let route = root.join("layout.json");
    write(&route, &layout())?;
    let base = scripts(&main, &route, &game, &key)?;

    let vault = root.join("keys");
    let publishing = publish::random_key()?;
    let runtime = publish::random_key()?;
    call(
        "new-keyset",
        &[Path::new("9"), Path::new("3"), Path::new("1"), &vault],
        &[&publishing, &runtime],
        true,
    )?;
    let trust = vault.join("authority.json");
    let signer = vault.join("publisher.tvkey");
    let reader = vault.join("runtime.tvkey");
    let older = vault.join("profile.json");
    let newer = root.join("second.json");
    let mut updated: Value = serde_json::from_slice(&fs::read(&older)?)?;
    updated["revision"] = json!(2);
    write(&newer, &updated)?;
    let old = root.join("previous");
    let new = root.join("new");
    let spec = root.join("plan.json");
    let mut recipe = plan(root, "language")?;
    write(&spec, &recipe)?;
    let kind = Path::new("language");
    let id = Path::new("5");
    let prepare = |profile: &Path, release: &Path| -> Result<Value> {
        let run = |mode: &str| {
            call(
                "with-keyset",
                &[
                    &trust,
                    &reader,
                    Path::new("prepare-addon-depot"),
                    &main,
                    &route,
                    &game,
                    profile,
                    kind,
                    id,
                    release,
                    Path::new(mode),
                ],
                &[&runtime],
                true,
            )
        };
        run("preview")?;
        run("candidate")
    };
    let op = Path::new("package-addon");
    call(
        "with-keyset",
        &[&trust, &signer, op, &main, &install, &older, &spec, &old],
        &[&publishing],
        true,
    )?;
    let first = prepare(&older, &old)?;
    recipe["groups"] = json!([recipe["groups"][0], list(root, 2, b"second")?]);
    write(&spec, &recipe)?;
    let second = call(
        "with-keyset",
        &[
            &trust,
            &signer,
            op,
            &main,
            &install,
            &newer,
            &spec,
            Path::new("--previous"),
            Path::new("1"),
            &old.join(LANGUAGE),
            &new,
        ],
        &[&publishing],
        true,
    )?;
    let last = prepare(&newer, &new)?;
    let record = addon_fixture(&base, &first, &last);
    let file = root.join("observation.json");
    write(&file, &record)?;
    let inspect = |role: &Path,
                   secret: &[u8; 32],
                   pack: &Path,
                   profile: &Path,
                   previous: &Path,
                   release: &Path,
                   ok| {
        call(
            "with-keyset",
            &[
                &trust,
                role,
                Path::new("check-addon-delivery"),
                &main,
                &route,
                &game,
                pack,
                id,
                &older,
                previous,
                profile,
                release,
                &file,
            ],
            &[secret],
            ok,
        )
    };
    let invoke = |role: &Path, secret: &[u8; 32], pack: &Path, profile: &Path, ok| {
        inspect(role, secret, pack, profile, &old, &new, ok)
    };
    let run = |ok| invoke(&reader, &runtime, kind, &newer, ok);
    invoke(&signer, &publishing, kind, &newer, false)?;
    invoke(&reader, &key, kind, &newer, false)?;
    invoke(&reader, &runtime, Path::new("expansion"), &newer, false)?;
    invoke(&reader, &runtime, kind, &older, false)?;
    let original = fs::read(&trust)?;
    let mut limited: Value = serde_json::from_slice(&original)?;
    limited["minimum_revision"] = json!(2);
    write(&trust, &limited)?;
    call(
        "with-keyset",
        &[
            &trust,
            &reader,
            Path::new("check-addon-depot"),
            &main,
            &route,
            &game,
            &newer,
            kind,
            id,
            &new,
            Path::new("candidate"),
        ],
        &[&runtime],
        true,
    )?;
    assert_eq!(run(false)?["cause"], "release outside key authority");
    fs::write(&trust, original)?;
    let report = run(true)?;
    assert_eq!(report["base_code_signature_verified"], false);
    assert_eq!(report["remote_verified"], false);
    assert_eq!(report["base_groups_verified"], false);
    assert_eq!(report["base_revision"], 30);
    assert_eq!(report["full_verified"], true);
    assert_eq!(report["observation"], record);
    assert_eq!(report["changed_depots"], json!([103]));
    for field in ["files", "bytes"] {
        assert_eq!(report["local_update"][field], second["update"][field]);
    }
    assert_eq!(
        report["local_update"]["files"],
        json!(["catalog.tvset", "group-00000002.tvseal"])
    );

    let nested = old.join("nested");
    fs::rename(&new, &nested)?;
    for (a, b) in [
        (&old, &old),
        (&old, &nested),
        (&nested, &old),
        (&game, &old),
        (&old, &game),
    ] {
        let denied = inspect(&reader, &runtime, kind, &newer, a, b, false)?;
        assert!(denied["cause"].as_str().unwrap().contains("disjoint"));
    }
    fs::rename(&nested, &new)?;
    let mut client_tag = record.clone();
    client_tag["delivery"]["origin"] = json!("client");
    write(&file, &client_tag)?;
    let declared = run(true)?;
    assert_eq!(declared["observation"], client_tag);
    assert_eq!(declared["remote_verified"], false);
    let previous = &record["delivery"]["before"];
    for (field, value) in [
        ("/version", json!(2)),
        ("/directory", json!("expansion-00000005")),
        (
            "/base_catalog_blake3_256",
            first["catalog_blake3_256"].clone(),
        ),
        (
            "/base_layout_blake3_256",
            first["layout_blake3_256"].clone(),
        ),
        ("/delivery", json!([])),
        ("/delivery/version", json!(2)),
        ("/delivery/app", json!(101)),
        ("/delivery/origin", json!("guess")),
        ("/delivery/state", json!("paused")),
        ("/delivery/isolated_remote_update", json!(false)),
        ("/delivery/download_bytes", json!(10)),
        ("/delivery/elapsed_ms", json!(0)),
        ("/delivery/after/build", json!(1)),
        ("/delivery/before/revision", json!(30)),
        (
            "/delivery/after/catalog_blake3_256",
            base["catalog_blake3_256"].clone(),
        ),
        ("/delivery/before/depots/0/id", json!(102)),
        ("/delivery/before/depots", json!([previous["depots"][0]])),
        ("/delivery/before/depots", json!([previous["depots"][1]])),
        (
            "/delivery/after/depots/0/manifest",
            previous["depots"][0]["manifest"].clone(),
        ),
        ("/delivery/after/depots/1/manifest", json!("999")),
        ("/delivery/after/depots/0/manifest", json!("101")),
        ("/delivery/after/depots/1/manifest", json!("0101")),
    ] {
        let mut bad = record.clone();
        *bad.pointer_mut(field).unwrap() = value;
        write(&file, &bad)?;
        run(false)?;
    }
    let mut extra = record.clone();
    extra["delivery"]["before"]["depots"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":102,"manifest":"222"}));
    write(&file, &extra)?;
    run(false)?;
    let mut extra = record.clone();
    extra["note"] = json!("unrecognized");
    write(&file, &extra)?;
    run(false)?;

    write(&file, &record)?;
    for path in [
        old.join(LANGUAGE).join("group-00000002.tvseal"),
        new.join(LANGUAGE).join("group-00000001.tvseal"),
        game.join("depot-preview/app_build_100.vdf"),
        game.join("depot-candidate/depot_build_101.vdf"),
        old.join("depot-preview/depot_build_103.vdf"),
        old.join("depot-candidate/app_build_100.vdf"),
        new.join("depot-preview/app_build_100.vdf"),
        new.join("depot-candidate/depot_build_103.vdf"),
        install.join("NOTICES.txt"),
    ] {
        let original = fs::read(&path)?;
        let mut damaged = original.clone();
        *damaged.last_mut().unwrap() ^= 1;
        fs::write(&path, &damaged)?;
        run(false)?;
        fs::write(path, original)?;
    }
    assert_eq!(run(true)?, report);
    Ok(())
}
