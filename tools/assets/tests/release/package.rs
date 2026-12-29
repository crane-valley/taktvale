use super::{Temp, call};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path, process::Command};
use taktvale_assets::Store;
use taktvale_pack::{hash, release::publish};

fn inventory(root: &Path) -> Result<BTreeMap<String, blake3::Hash>> {
    fs::read_dir(root)?
        .map(|file| {
            let file = file?;
            Ok((
                file.file_name().to_string_lossy().into_owned(),
                hash(&fs::read(file.path())?),
            ))
        })
        .collect()
}

fn write(path: &Path, value: &Value) -> Result<()> {
    Ok(fs::write(path, serde_json::to_vec(value)?)?)
}

fn create_player(root: &Path, manifest: &Path) -> Result<()> {
    fs::create_dir_all(root.join("game/src"))?;
    fs::write(
        manifest,
        "[package]\nname='fixture'\nversion='0.1.0'\nedition='2024'\n",
    )?;
    fs::write(
        root.join("game/src/main.rs"),
        r#"fn main() { assert!(std::path::Path::new("catalog.tvset").is_file()); }"#,
    )?;
    fs::write(
        root.join("game/build.rs"),
        r#"fn main() { assert!(std::io::Read::bytes(std::io::stdin().lock()).next().is_none()); }"#,
    )?;
    ensure!(
        Command::new("cargo")
            .current_dir(root.join("game"))
            .env_remove("CARGO")
            .args(["generate-lockfile", "--offline"])
            .status()?
            .success()
    );
    Ok(())
}

fn reject_invalid_updates(apply: &[&Path; 5], reading: &[&[u8; 32]], full: &Path) -> Result<()> {
    let update = "apply-update";
    let [_, _, old, delta, restored] = *apply;
    let file = delta.join("group-00000002.tvseal");
    let good = fs::read(&file)?;
    fs::write(delta.join("extra"), b"no")?;
    call(update, apply, reading, false)?;
    fs::remove_file(delta.join("extra"))?;
    fs::remove_file(&file)?;
    call(update, apply, reading, false)?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(full.join("group-00000002.tvseal"), &file)?;
        call(update, apply, reading, false)?;
        fs::remove_file(&file)?;
    }
    fs::write(&file, fs::read(old.join("group-00000002.tvseal"))?)?;
    call(update, apply, reading, false)?;
    let mut extended = good.clone();
    extended.push(0);
    fs::write(&file, extended)?;
    let rejected = call(update, apply, reading, false)?;
    assert_eq!(rejected["cause"], "release length mismatch");
    assert!(!restored.exists());
    let mut damaged = good.clone();
    damaged[232] ^= 1;
    fs::write(&file, damaged)?;
    call(update, apply, reading, false)?;
    assert!(!restored.exists());
    fs::write(&file, good)?;
    #[cfg(not(unix))]
    let _ = full;
    Ok(())
}

#[test]
fn encrypted_update_carries_only_the_changed_group_and_restores_the_complete_install() -> Result<()>
{
    let temp = Temp::new("delivery")?;
    let root = &temp.0;
    let store = root.join("objects");
    fs::create_dir(&store)?;
    let manifest = root.join("game/Cargo.toml");
    create_player(root, &manifest)?;
    let authority = publish::random_key()?;
    let key = publish::random_key()?;
    let wrong = publish::random_key()?;
    let signing = &[&*authority, &*key];
    let reading = &[&*key];
    let profile = root.join("policy.json");
    let plan = root.join("release.json");
    let notices = root.join("approved.txt");
    fs::write(&notices, "Synthetic fixture")?;
    let public = blake3::Hash::from_bytes(publish::public_key(&authority)?);
    let policy = |revision| {
        json!({
            "version":1,"game":9,"target":3,"revision":revision,"protection":"encrypted",
            "publisher":public.to_hex().as_str()
        })
    };
    let list = |part, data: &[u8]| -> Result<_> {
        let source = root.join("unpublished source name");
        fs::write(&source, data)?;
        let (identity, _) = Store::open(&store)?.register(&source)?;
        let path = root.join(format!("recipe-{part}.json"));
        write(
            &path,
            &json!({"version":1,"target":3,"products":[{
                "id":1,"kind":2,"version":1,"dependencies":[],"cooked":identity,"replaceable":part==2
            }]}),
        )?;
        Ok(json!({"id":part,"list":path}))
    };
    let stable = list(1, &vec![5; 2 << 20])?;
    let changing = list(2, b"before")?;
    let mut recipe = json!({"version":1,"game":9,"store":store,"manifest":manifest,
        "bin":"fixture","notices":notices,"groups":[changing,stable]});
    write(&profile, &policy(7))?;
    write(&plan, &recipe)?;
    let a = root.join("initial");
    let old = a.join("Taktvale");
    let publish = "package-release";
    let first = call(publish, &[&profile, &plan, &a], signing, true)?;
    assert_eq!(first["sealed"], json!([1, 2]));
    assert_eq!(first["reused"], json!([]));
    let original = inventory(&old)?;
    assert_eq!(original.len(), 5);
    call("check-package", &[&profile, &old], reading, true)?;
    call("check-package", &[&profile, &old], &[&wrong], false)?;
    call(publish, &[&profile, &plan, &a], signing, false)?;

    let b = root.join("next version");
    let full = b.join("Taktvale");
    let delta = b.join("update");
    let args = [
        &*profile,
        &*plan,
        Path::new("--previous"),
        Path::new("7"),
        &*old,
        &*b,
    ];
    call(publish, &args, signing, false)?;
    assert!(!b.exists());
    write(&profile, &policy(8))?;
    call("check-package", &[&profile, &old], reading, false)?;
    list(2, b"after!")?;
    // No read of the original object is needed to carry forward an authenticated group.
    let store = Store::open(&store)?;
    let stable_file = old.join("group-00000001.tvseal");
    let original_file = fs::read(&stable_file)?;
    let mut damaged = original_file.clone();
    damaged[1024] ^= 1;
    fs::write(&stable_file, damaged)?;
    call(publish, &args, signing, false)?;
    assert!(!b.exists());
    fs::write(&stable_file, &original_file)?;
    let unchanged = hash(&vec![5; 2 << 20]);
    fs::remove_file(store.root().join(unchanged.to_hex().as_str()))?;
    call(publish, &args, &[&authority, &wrong], false)?;
    call(publish, &args, &[&wrong, &key], false)?;
    assert!(!b.exists());
    let second = call(publish, &args, signing, true)?;
    assert_eq!(second["reused"], json!([1]));
    assert_eq!(second["sealed"], json!([2]));
    assert_eq!(
        second["update"]["files"],
        json!(["catalog.tvset", "group-00000002.tvseal"])
    );
    assert_eq!(second["update"]["install_verified"], true);
    assert!(second["update"]["bytes"].as_u64().unwrap() < 1024);
    assert_eq!(fs::read(full.join("group-00000001.tvseal"))?, original_file);
    let expected = inventory(&full)?;
    assert_eq!(inventory(&b.join("install test/Taktvale"))?, expected);
    let restored = root.join("restored");
    let applied = restored.join("Taktvale");
    let apply = [&*profile, Path::new("7"), &*old, &*delta, &*restored];
    let update = "apply-update";
    reject_invalid_updates(&apply, reading, &full)?;
    let result = call(update, &apply, reading, true)?;
    assert_eq!(result["install_bytes"], second["install_bytes"]);
    assert_eq!(inventory(&applied)?, expected);
    call(update, &apply, reading, false)?;
    let player = format!("player{}", std::env::consts::EXE_SUFFIX);
    ensure!(
        Command::new(applied.join(&player))
            .current_dir(&applied)
            .status()?
            .success()
    );
    fs::write(applied.join("NOTICES.txt"), b"wrong")?;
    call("check-package", &[&profile, &applied], reading, false)?;
    fs::write(applied.join("NOTICES.txt"), fs::read(&notices)?)?;
    fs::write(applied.join(&player), b"broken")?;
    call("check-package", &[&profile, &applied], reading, false)?;

    let c = root.join("third");
    write(&profile, &policy(9))?;
    recipe["groups"] = json!([stable]);
    write(&plan, &recipe)?;
    let third = call(
        publish,
        &[
            &profile,
            &plan,
            Path::new("--previous"),
            Path::new("8"),
            &full,
            &c,
        ],
        signing,
        true,
    )?;
    assert_eq!(third["update"]["files"], json!(["catalog.tvset"]));
    assert_eq!(third["update"]["removed"], json!([2]));
    assert_eq!(third["sealed"], json!([]));
    assert_eq!(third["reused"], json!([1]));
    assert!(!c.join("Taktvale/group-00000002.tvseal").exists());
    assert_eq!(inventory(&old)?, original);
    assert_eq!(inventory(&full)?, expected);

    // A new executable must travel even when every group is unchanged.
    let player_only = root.join("new player");
    write(&profile, &policy(10))?;
    fs::write(
        root.join("game/src/main.rs"),
        r#"fn main() { println!("revised player"); }"#,
    )?;
    let changed = call(
        publish,
        &[
            &profile,
            &plan,
            Path::new("--previous"),
            Path::new("9"),
            &c.join("Taktvale"),
            &player_only,
        ],
        signing,
        true,
    )?;
    assert_eq!(changed["update"]["files"], json!(["catalog.tvset", player]));
    assert_eq!(changed["sealed"], json!([]));
    assert_eq!(changed["reused"], json!([1]));
    let revised = player_only.join("install test/Taktvale");
    assert_eq!(
        inventory(&revised)?,
        inventory(&player_only.join("Taktvale"))?
    );
    let output = Command::new(revised.join(&player))
        .current_dir(&revised)
        .output()?;
    assert!(output.status.success());
    assert_eq!(
        std::str::from_utf8(&output.stdout)?.trim(),
        "revised player"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(revised.join(&player), fs::Permissions::from_mode(0o644))?;
        let rejected = call("check-package", &[&profile, &revised], reading, false)?;
        assert_eq!(rejected["cause"], "invalid player permissions");
    }

    let mut signed = policy(11);
    let mods = publish::random_key()?;
    signed["mod_publisher"] = json!(
        blake3::Hash::from_bytes(publish::public_key(&mods)?)
            .to_hex()
            .as_str()
    );
    signed["protection"] = json!("signed");
    write(&profile, &signed)?;
    let d = root.join("signed");
    recipe["groups"] = json!([changing, changing]);
    write(&plan, &recipe)?;
    call(publish, &[&profile, &plan, &d], &[&authority], false)?;
    assert!(!d.exists());
    recipe["groups"] = json!([changing]);
    write(&plan, &recipe)?;
    call(publish, &[&profile, &plan, &d], &[&authority], true)?;
    let shipped = d.join("Taktvale");
    call("check-package", &[&profile, &shipped], &[], true)?;
    list(3, b"replacement")?;
    let source = root.join("layer.tvpack");
    let recipe3 = root.join("recipe-3.json");
    let raw = call("build-pack", &[store.root(), &recipe3, &source], &[], true)?;
    let overlay = root.join("layer.tvseal");
    let mod_args = [
        &*profile,
        &*source,
        Path::new(raw["index_blake3_256"].as_str().unwrap()),
        &*shipped,
        Path::new("2"),
        &*overlay,
    ];
    call("seal-group-mod", &mod_args, &[&authority], false)?;
    call("seal-group-mod", &mod_args, &[&mods], true)?;
    // A changed notice and an added group must travel even if the player did not change.
    signed["revision"] = json!(12);
    write(&profile, &signed)?;
    fs::write(&notices, b"Revised notices")?;
    recipe["groups"] = json!([changing,{"id":3,"list":recipe3}]);
    write(&plan, &recipe)?;
    let e = root.join("revised");
    let update = call(
        publish,
        &[
            &profile,
            &plan,
            Path::new("--previous"),
            Path::new("11"),
            &shipped,
            &e,
        ],
        &[&authority],
        true,
    )?;
    assert_eq!(
        update["update"]["files"],
        json!(["NOTICES.txt", "catalog.tvset", "group-00000003.tvseal"])
    );
    assert_eq!(update["sealed"], json!([3]));
    assert_eq!(update["reused"], json!([2]));
    Ok(())
}
