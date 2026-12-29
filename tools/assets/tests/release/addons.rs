#[path = "optional_delivery.rs"]
mod delivery;
#[path = "optional_depots.rs"]
mod depots;

use super::{Temp, call, create_player, inventory, list, write};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_pack::release::publish;

const EXPANSION: &str = "expansion-00000005";
const LANGUAGE: &str = "language-00000005";

fn profile(revision: u64, seed: &[u8; 32], mode: &str) -> Result<Value> {
    let publisher = blake3::Hash::from_bytes(publish::public_key(seed)?);
    Ok(json!({"version":1,"game":9,"target":3,"revision":revision,
        "protection":mode,"publisher":publisher.to_hex().as_str()}))
}

fn base(root: &Path, seed: &[u8; 32], key: &[u8; 32]) -> Result<()> {
    let store = root.join("objects");
    fs::create_dir(&store)?;
    let manifest = root.join("game/Cargo.toml");
    create_player(root, &manifest)?;
    let notices = root.join("notices");
    fs::write(&notices, "Base notices")?;
    let policy = root.join("base.json");
    write(&policy, &profile(30, seed, "encrypted")?)?;
    let plan = root.join("base-plan.json");
    write(
        &plan,
        &json!({"version":1,"game":9,"store":store,"manifest":manifest,
        "bin":"fixture","features":["shipping"],"notices":notices,
        "groups":[list(root,1,b"base")?]}),
    )?;
    call(
        "package-release",
        &[&policy, &plan, &root.join("base")],
        &[seed, key],
        true,
    )?;
    Ok(())
}

fn plan(root: &Path, kind: &str) -> Result<Value> {
    let notices = root.join("extra-notices");
    fs::write(&notices, "Extra notices")?;
    Ok(json!({"version":1,"game":9,"kind":kind,"id":5,
        "minimum_base_revision":30,"maximum_base_revision":32,"compression":"paged",
        "store":root.join("objects"),"notices":notices,
        "groups":[list(root,1,&vec![9;1<<17])?,list(root,2,b"first")?,list(root,3,b"retire")?]}))
}

#[test]
fn publish_and_reconstruct_independent_optional_content() -> Result<()> {
    let tmp = Temp::new("add-ons")?;
    let root = &tmp.0;
    let base_seed = publish::random_key()?;
    let base_key = publish::random_key()?;
    base(root, &base_seed, &base_key)?;
    let main = root.join("base.json");
    let install = root.join("base/Taktvale");
    let original = inventory(&install)?;
    let future = root.join("future");
    let later = root.join("future.json");
    write(&later, &profile(33, &base_seed, "encrypted")?)?;
    call(
        "package-release",
        &[&later, &root.join("base-plan.json"), &future],
        &[&base_seed, &base_key],
        true,
    )?;
    let unsupported = future.join("Taktvale");
    let policy = root.join("extra.json");
    let spec = root.join("extra-plan.json");
    let signer = publish::random_key()?;
    let key = publish::random_key()?;
    let signing = &[&*signer, &*key];
    let reading = &[&*key];
    let mut recipe = plan(root, "expansion")?;
    let first = root.join("first");
    let old = first.join(EXPANSION);
    let publish = |dest: &Path, ok| {
        call(
            "package-addon",
            &[&main, &install, &policy, &spec, dest],
            signing,
            ok,
        )
    };
    let check = |kind: &str, number: &str, dir: &Path, keys: &[&[u8; 32]], ok| {
        call(
            "check-addon",
            &[
                &main,
                &install,
                &policy,
                Path::new(kind),
                Path::new(number),
                dir,
            ],
            keys,
            ok,
        )
    };
    let settings = profile(1, &signer, "encrypted")?;
    write(&policy, &settings)?;
    for (field, value) in [
        ("kind", json!("base")),
        ("id", json!(0)),
        ("minimum_base_revision", json!(0)),
        ("minimum_base_revision", json!(31)),
        ("maximum_base_revision", json!(29)),
        ("store", json!("relative")),
        ("game", json!(8)),
        ("bin", json!("player")),
        ("compression", Value::Null),
        ("compression", json!({"paged":null})),
        ("kind", json!({"expansion":null})),
    ] {
        let mut invalid = recipe.clone();
        invalid[field] = value;
        write(&spec, &invalid)?;
        publish(&first, false)?;
        ensure!(!first.exists());
    }
    write(&spec, &recipe)?;
    for (field, value) in [
        ("target", json!(2)),
        ("game", json!(8)),
        (
            "mod_publisher",
            profile(1, &base_seed, "signed")?["publisher"].clone(),
        ),
    ] {
        let mut wrong = settings.clone();
        wrong[field] = value;
        write(&policy, &wrong)?;
        publish(&first, false)?;
        ensure!(!first.exists());
    }
    write(&policy, &settings)?;
    publish(&install.join("inside"), false)?;
    let trusted = fs::read(&main)?;
    let mut delegated: Value = serde_json::from_slice(&trusted)?;
    delegated["mod_publisher"] = settings["publisher"].clone();
    write(&main, &delegated)?;
    assert_eq!(
        publish(&first, false)?["cause"],
        "incompatible add-on profile"
    );
    fs::write(&main, trusted)?;
    let base_notices = install.join("NOTICES.txt");
    let saved = fs::read(&base_notices)?;
    fs::write(&base_notices, b"unexpected")?;
    assert_eq!(publish(&first, false)?["cause"], "notices mismatch");
    fs::write(&base_notices, &saved)?;
    let late = call(
        "package-addon",
        &[&later, &unsupported, &policy, &spec, &first],
        signing,
        false,
    )?;
    assert_eq!(late["cause"], "incompatible base revision");
    ensure!(!first.exists());
    let mut other = recipe.clone();
    other["id"] = json!(16);
    write(&spec, &other)?;
    let high = root.join("another");
    let high_name = "expansion-00000010";
    assert_eq!(publish(&high, true)?["directory"], high_name);
    let path = high.join(high_name);
    check("expansion", "16", &path, reading, true)?;
    for invalid in ["+16", "016", "00000010", "0x10", "0", "4294967296"] {
        check("expansion", invalid, &path, reading, false)?;
    }
    write(&spec, &recipe)?;
    let issued = publish(&first, true)?;
    assert_eq!(issued["sealed"], json!([1, 2, 3]));
    assert_eq!(issued["paged"], json!([1]));
    assert_eq!(issued["directory"], EXPANSION);
    assert_eq!(issued["base_groups_verified"], false);
    assert_eq!(issued["base_revision"], 30);
    assert_eq!(issued["revision"], 1);
    let before = inventory(&old)?;
    assert_eq!(before.len(), 5);
    publish(&first, false)?;
    check("expansion", "5", &old, &[&base_key], false)?;
    check("expansion", "4", &old, reading, false)?;
    check("language", "5", &old, reading, false)?;
    check("expansion", "5", &install, reading, false)?;
    call("check-package", &[&policy, &old], reading, false)?;
    let verified = check("expansion", "5", &old, reading, true)?;
    assert_eq!(verified["catalog_blake3_256"], issued["catalog_blake3_256"]);
    assert_eq!(verified["audited_product_bytes"], (1 << 17) + 11);
    let unexpected = old.join("extra");
    fs::write(&unexpected, b"extra")?;
    check("expansion", "5", &old, reading, false)?;
    fs::remove_file(unexpected)?;

    let second = root.join("second");
    let new = second.join(EXPANSION);
    let update = second.join("update");
    let promote = |revision: &str, dest: &Path, ok| {
        call(
            "package-addon",
            &[
                &main,
                &install,
                &policy,
                &spec,
                Path::new("--previous"),
                Path::new(revision),
                &old,
                dest,
            ],
            signing,
            ok,
        )
    };
    write(&policy, &profile(2, &signer, "encrypted")?)?;
    recipe["groups"] = json!([recipe["groups"][0], list(root, 2, b"second")?]);
    write(&spec, &recipe)?;
    promote("2", &second, false)?;
    fs::write(&base_notices, b"unexpected")?;
    assert_eq!(promote("1", &second, false)?["cause"], "notices mismatch");
    fs::write(&base_notices, &saved)?;
    let late = call(
        "package-addon",
        &[
            &later,
            &unsupported,
            &policy,
            &spec,
            Path::new("--previous"),
            Path::new("1"),
            &old,
            &second,
        ],
        signing,
        false,
    )?;
    assert_eq!(late["cause"], "incompatible base revision");
    promote("1", &old.join("inside"), false)?;
    let changed = old.join("group-00000003.tvseal");
    let retired = fs::read(&changed)?;
    fs::write(&changed, b"damaged")?;
    promote("1", &second, false)?;
    ensure!(!second.exists());
    fs::write(&changed, &retired)?;
    let report = promote("1", &second, true)?;
    assert_eq!(report["reused"], json!([1]));
    assert_eq!(report["sealed"], json!([2]));
    assert_eq!(report["update"]["removed"], json!([3]));
    assert_eq!(
        report["update"]["files"],
        json!(["catalog.tvset", "group-00000002.tvseal"])
    );
    assert_eq!(report["update"]["install_verified"], true);
    assert_eq!(
        inventory(&new)?,
        inventory(&second.join("install test").join(EXPANSION))?
    );
    let total = report["install_bytes"].as_u64().context("missing size")?;
    ensure!(
        report["update"]["bytes"]
            .as_u64()
            .context("missing delta")?
            < total
    );
    check("expansion", "5", &old, reading, false)?;
    let result = check("expansion", "5", &new, reading, true)?;
    let restored = root.join("reconstructed");
    let apply = |kind: &str, max: u64, ok| {
        call(
            "apply-addon-update",
            &[
                &main,
                &install,
                &policy,
                Path::new(kind),
                Path::new("5"),
                Path::new("1"),
                &old,
                &update,
                &restored,
                Path::new("--max-install-bytes"),
                Path::new(&max.to_string()),
            ],
            reading,
            ok,
        )
    };
    apply("language", total, false)?;
    fs::write(&base_notices, b"unexpected")?;
    assert_eq!(
        apply("expansion", total, false)?["cause"],
        "notices mismatch"
    );
    fs::write(&base_notices, &saved)?;
    let late = call(
        "apply-addon-update",
        &[
            &later,
            &unsupported,
            &policy,
            Path::new("expansion"),
            Path::new("5"),
            Path::new("1"),
            &old,
            &update,
            &restored,
        ],
        reading,
        false,
    )?;
    assert_eq!(late["cause"], "incompatible base revision");
    apply("expansion", total - 1, false)?;
    ensure!(!restored.exists());
    let payload = update.join("group-00000002.tvseal");
    let data = fs::read(&payload)?;
    fs::write(&payload, &data[..data.len() - 1])?;
    apply("expansion", total, false)?;
    fs::write(&payload, data)?;
    fs::write(update.join("extra"), b"extra")?;
    apply("expansion", total, false)?;
    fs::remove_file(update.join("extra"))?;
    ensure!(!restored.exists());
    assert_eq!(apply("expansion", total, true)?, result);
    apply("expansion", total, false)?;
    assert_eq!(inventory(&restored.join(EXPANSION))?, inventory(&new)?);
    assert_eq!(inventory(&old)?, before);
    write(&policy, &settings)?;
    check("expansion", "5", &old, reading, true)?;

    let language = root.join("translation");
    let translated = language.join(LANGUAGE);
    write(&spec, &plan(root, "language")?)?;
    let args = [&*main, &*install, &*policy, &*spec, &*language];
    let report = call("package-addon", &args, signing, true)?;
    assert_eq!(report["directory"], LANGUAGE);
    check("language", "5", &translated, reading, true)?;
    check("expansion", "5", &translated, reading, false)?;
    let saved = fs::read(translated.join("catalog.tvset"))?;
    fs::write(
        translated.join("catalog.tvset"),
        fs::read(old.join("catalog.tvset"))?,
    )?;
    check("language", "5", &translated, reading, false)?;
    fs::write(translated.join("catalog.tvset"), saved)?;
    write(&policy, &profile(2, &signer, "encrypted")?)?;
    promote("1", &root.join("wrong kind"), false)?;

    write(&policy, &profile(1, &signer, "signed")?)?;
    let signed = root.join("signed");
    let mut defaults = plan(root, "language")?;
    defaults.as_object_mut().unwrap().remove("compression");
    write(&spec, &defaults)?;
    let plain = call(
        "package-addon",
        &[&main, &install, &policy, &spec, &signed],
        &[&signer],
        true,
    )?;
    assert_eq!(plain["paged"], json!([]));
    let snapshot = signed.join(LANGUAGE);
    check("language", "5", &snapshot, &[], true)?;
    let notices = snapshot.join("NOTICES.txt");
    fs::write(&notices, b"modified")?;
    check("language", "5", &snapshot, &[], false)?;
    fs::write(&notices, b"Extra notices")?;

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
    let keyset = vault.join("profile.json");
    let managed = root.join("managed");
    let publish_vault = |envelope: &str, secret: &[u8; 32], ok| {
        call(
            "with-keyset",
            &[
                &trust,
                &vault.join(envelope),
                Path::new("package-addon"),
                &main,
                &install,
                &keyset,
                &spec,
                &managed,
            ],
            &[secret],
            ok,
        )
    };
    publish_vault("runtime.tvkey", &runtime, false)?;
    ensure!(!managed.exists());
    publish_vault("publisher.tvkey", &publishing, true)?;
    let verify = |envelope: &str, secret: &[u8; 32], ok| {
        call(
            "with-keyset",
            &[
                &trust,
                &vault.join(envelope),
                Path::new("check-addon"),
                &main,
                &install,
                &keyset,
                Path::new("language"),
                Path::new("5"),
                &managed.join(LANGUAGE),
            ],
            &[secret],
            ok,
        )
    };
    verify("publisher.tvkey", &publishing, false)?;
    verify("runtime.tvkey", &runtime, true)?;
    let next = root.join("managed-next.json");
    let mut edited: Value = serde_json::from_slice(&fs::read(&keyset)?)?;
    edited["revision"] = json!(2);
    write(&next, &edited)?;
    let second = root.join("managed release");
    let old = managed.join(LANGUAGE);
    let receipt = call(
        "with-keyset",
        &[
            &trust,
            &vault.join("publisher.tvkey"),
            Path::new("package-addon"),
            &main,
            &install,
            &next,
            &spec,
            Path::new("--previous"),
            Path::new("1"),
            &old,
            &second,
        ],
        &[&publishing],
        true,
    )?;
    assert_eq!(receipt["update"]["files"], json!(["catalog.tvset"]));
    let reconstructed = root.join("managed update");
    let apply_vault = |envelope: &str, secret: &[u8; 32], ok| {
        call(
            "with-keyset",
            &[
                &trust,
                &vault.join(envelope),
                Path::new("apply-addon-update"),
                &main,
                &install,
                &next,
                Path::new("language"),
                Path::new("5"),
                Path::new("1"),
                &old,
                &second.join("update"),
                &reconstructed,
            ],
            &[secret],
            ok,
        )
    };
    apply_vault("publisher.tvkey", &publishing, false)?;
    ensure!(!reconstructed.exists());
    apply_vault("runtime.tvkey", &runtime, true)?;
    assert_eq!(
        inventory(&reconstructed.join(LANGUAGE))?,
        inventory(&second.join(LANGUAGE))?
    );
    assert_eq!(inventory(&install)?, original);
    call("check-package", &[&main, &install], &[&base_key], true)?;
    Ok(())
}
