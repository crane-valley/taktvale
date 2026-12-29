//! Rehearse a data-only expansion alongside the protected player.
use super::{GAME, Player, TARGET, call, inventory, publish, register, write};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_pack::{
    PAGE,
    release::{AddonCatalog, AddonId, Catalog, Policy, Protection},
};

pub(super) fn update(
    root: &Path,
    base: [&Path; 3],
    player: &Player<'_>,
    products: [&[u8]; 3],
    resume: impl Fn() -> Result<()>,
) -> Result<Value> {
    let [profile, layout, release] = base;
    let [mission, scene, revised] = products;
    let before = inventory(player.install)?;
    let author = root.join("optional");
    let store = author.join("objects");
    fs::create_dir_all(&store)?;
    let groups = [register(&author, 1, mission)?, register(&author, 2, scene)?];
    let plan = author.join("plan.json");
    write(
        &plan,
        &json!({"version":1,"game":GAME,"kind":"expansion","id":5,
        "minimum_base_revision":1,"maximum_base_revision":2,"compression":"paged",
        "notices":player.install.join("NOTICES.txt"),"store":store,"groups":groups}),
    )?;
    let seed = publish::random_key()?;
    let content = publish::random_key()?;
    let publisher = publish::public_key(&seed)?;
    let policy = |revision: u64| -> Result<_> {
        let config = author.join(format!("profile-{revision}.json"));
        write(
            &config,
            &json!({"version":1,"game":GAME,"target":TARGET,"revision":revision,
            "protection":"encrypted","publisher":blake3::Hash::from_bytes(publisher).to_hex().as_str()}),
        )?;
        Ok(config)
    };
    let first = policy(7)?;
    let second = policy(8)?;
    let a = author.join("initial");
    let b = author.join("revised");
    let id = AddonId::Expansion(5u32.try_into()?);
    let name = id.directory_name();
    let old = a.join(&name);
    let new = b.join(&name);
    let kind = Path::new("expansion");
    let number = Path::new("5");
    let signing = &[&*seed, &*content];
    let reading = &[&*content];
    let prepare = |config: &Path, package: &Path, published: &Value| -> Result<Value> {
        let run = |mode: &str| -> Result<Value> {
            let args = [
                profile,
                layout,
                release,
                config,
                kind,
                number,
                package,
                Path::new(mode),
            ];
            let report = call("prepare-addon-depot", &args, reading, true)?;
            assert_eq!(call("check-addon-depot", &args, reading, true)?, report);
            assert_eq!(report["uploaded"], false);
            assert_eq!(report["depots"][0]["id"], 104);
            for field in [
                "catalog_blake3_256",
                "base_catalog_blake3_256",
                "install_bytes",
            ] {
                assert_eq!(report[field], published[field]);
            }
            Ok(report)
        };
        run("preview")?;
        run("candidate")
    };
    let initial = call(
        "package-addon",
        &[profile, player.install, &first, &plan, &a],
        signing,
        true,
    )?;
    let previous = prepare(&first, &a, &initial)?;
    let original = inventory(&old)?;
    register(&author, 2, revised)?;
    let prior = Path::new("7");
    let changed = call(
        "package-addon",
        &[
            profile,
            player.install,
            &second,
            &plan,
            Path::new("--previous"),
            prior,
            &old,
            &b,
        ],
        signing,
        true,
    )?;
    drop(seed);
    let next = prepare(&second, &b, &changed)?;
    assert_eq!(changed["reused"], json!([1]));
    assert_eq!(changed["sealed"], json!([2]));
    assert_eq!(changed["paged"], json!([1, 2]));
    let delta = b.join("update");
    assert_eq!(
        changed["update"]["files"],
        json!(["catalog.tvset", "group-00000002.tvseal"])
    );
    let bytes = fs::metadata(delta.join("catalog.tvset"))?.len()
        + fs::metadata(delta.join("group-00000002.tvseal"))?.len();
    assert_eq!(changed["update"]["bytes"], bytes);
    let parent = call(
        "check-depots",
        &[profile, layout, release, Path::new("candidate")],
        &[player.content],
        true,
    )?;
    let record = super::super::delivery::addon_fixture(&parent, &previous, &next);
    let file = author.join("delivery.json");
    write(&file, &record)?;
    let args = [
        profile, layout, release, kind, number, &first, &a, &second, &b, &file,
    ];
    let receipt = call("check-addon-delivery", &args, reading, true)?;
    assert_eq!(receipt["observation"], record);
    assert_eq!(receipt["changed_depots"], json!([104]));
    assert_eq!(receipt["remote_verified"], false);
    assert_eq!(receipt["local_update"]["bytes"], bytes);
    assert_eq!(receipt["local_update"]["files"], changed["update"]["files"]);
    let required = parent["depots"].as_array().unwrap();
    assert_eq!(required.len(), 3);
    for entry in required {
        let mut mixed = record.clone();
        let mount = mixed["delivery"]["after"]["depots"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|m| m["id"] == entry["id"])
            .context("missing required depot")?;
        mount["manifest"] = json!("10001");
        write(&file, &mixed)?;
        let denied = call("check-addon-delivery", &args, reading, false)?;
        assert_eq!(
            denied["cause"],
            format!("manifest change mismatch for depot {}", entry["id"])
        );
    }
    write(&file, &record)?;
    let output = author.join("restored");
    let applied = call(
        "apply-addon-update",
        &[
            profile,
            player.install,
            &second,
            kind,
            number,
            prior,
            &old,
            &delta,
            &output,
        ],
        reading,
        true,
    )?;
    assert_eq!(applied["install_bytes"], changed["install_bytes"]);
    let restored = output.join(&name);
    assert_eq!(inventory(&restored)?, inventory(&new)?);
    let sibling = player
        .install
        .parent()
        .context("missing client directory")?
        .join(&name);
    fs::rename(&restored, &sibling)?;
    let checked = call(
        "check-addon",
        &[profile, player.install, &second, kind, number, &sibling],
        reading,
        true,
    )?;
    assert_eq!(checked, applied);
    let base_policy = Policy {
        game: GAME,
        target: TARGET,
        revision: player.revision,
        protection: Protection::Encrypted,
        publisher: player.publisher,
        mod_publisher: None,
    };
    let base = Catalog::open(
        &fs::read(player.install.join("catalog.tvset"))?,
        base_policy,
    )?;
    let policy = Policy {
        revision: 8,
        publisher,
        ..base_policy
    };
    let extra = AddonCatalog::open(&fs::read(sibling.join("catalog.tvset"))?, &base, policy, id)?;
    {
        let group = extra.group(2).context("missing scene group")?;
        let mut reader = extra.open_group(
            2,
            fs::File::open(sibling.join(group.file_name()))?,
            Some(&content),
        )?;
        ensure!(reader.window(1, 0, revised.len(), PAGE)?.bytes() == revised);
    }
    player.verified(profile)?;
    resume()?;
    fs::rename(sibling, restored)?;
    player.verified(profile)?;
    resume()?;
    assert_eq!(inventory(player.install)?, before);
    assert_eq!(inventory(&old)?, original);
    Ok(
        json!({"install_bytes":changed["install_bytes"],"patch_bytes":bytes,
        "reused":changed["reused"],"base_unchanged":true,"uploaded":false,
        "delivery_origin":receipt["observation"]["delivery"]["origin"],
        "remote_verified":receipt["remote_verified"]}),
    )
}
