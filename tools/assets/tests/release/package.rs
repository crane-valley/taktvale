#[path = "addons.rs"]
mod addons;
#[path = "crossing.rs"]
mod crossing;
#[path = "delivery.rs"]
mod delivery;
#[path = "depots.rs"]
mod depots;
#[path = "grouping.rs"]
mod grouping;
#[path = "keysets.rs"]
mod keysets;
#[path = "mods.rs"]
mod mods;
#[path = "settings.rs"]
mod settings;
#[cfg(windows)]
#[path = "signing.rs"]
mod signing;
#[path = "symbols.rs"]
mod symbols;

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

#[cfg(unix)]
fn check_modes(root: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    for item in fs::read_dir(root)? {
        let item = item?;
        let expected = if item.file_name() == "player" {
            0o755
        } else {
            0o644
        };
        assert_eq!(item.metadata()?.permissions().mode() & 0o7777, expected);
    }
    Ok(())
}

fn create_player(root: &Path, manifest: &Path) -> Result<()> {
    fs::create_dir_all(root.join("game/src"))?;
    fs::write(
        manifest,
        "[package]\nname='fixture'\nversion='0.1.0'\nedition='2024'\n[features]\nshipping=[]\n",
    )?;
    fs::write(
        root.join("game/src/main.rs"),
        r#"fn main() { assert!(cfg!(feature="shipping")); assert!(std::path::Path::new("catalog.tvset").is_file()); }"#,
    )?;
    fs::write(
        root.join("game/build.rs"),
        r#"fn main() {
            assert!(std::io::Read::bytes(std::io::stdin().lock()).next().is_none());
            if std::path::Path::new("../simulate-edit").exists() {
                std::fs::write("../recipe-2.json", b"{}").unwrap();
            }
        }"#,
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

fn reject_substitution(
    profile: &Path,
    previous: &str,
    old: &Path,
    package: &Path,
    name: &str,
    keys: &[&[u8; 32]],
) -> Result<()> {
    let update = package.join("update");
    let dest = package.join("failed-install");
    let path = update.join(name);
    let original = fs::read(&path)?;
    let mut changed = original.clone();
    changed[0] ^= 1;
    fs::write(&path, changed)?;
    call(
        "apply-update",
        &[profile, Path::new(previous), old, &update, &dest],
        keys,
        false,
    )?;
    assert!(!dest.exists());
    fs::write(path, original)?;
    Ok(())
}

fn reject_invalid_updates(apply: &[&Path; 5], reading: &[&[u8; 32]], full: &Path) -> Result<()> {
    let update = "apply-update";
    let [_, _, old, delta, restored] = *apply;
    let mut wrong_base = *apply;
    wrong_base[1] = Path::new("6");
    let rejected = call(update, &wrong_base, &[], false)?;
    assert_eq!(rejected["cause"], "catalog policy mismatch");
    let prior = old.join("NOTICES.txt");
    let original = fs::read(&prior)?;
    fs::write(&prior, b"altered")?;
    let rejected = call(update, apply, reading, false)?;
    assert_eq!(rejected["cause"], "notices mismatch");
    fs::write(prior, original)?;
    assert!(!restored.exists());
    let file = delta.join("group-00000002.tvseal");
    let good = fs::read(&file)?;
    fs::write(delta.join("extra"), b"no")?;
    let rejected = call(update, apply, &[], false)?;
    assert_eq!(rejected["cause"], "unexpected package entry");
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

fn list(root: &Path, part: u32, data: &[u8]) -> Result<Value> {
    let source = root.join("unpublished source name");
    fs::write(&source, data)?;
    let (identity, _) = Store::open(&root.join("objects"))?.register(&source)?;
    let path = root.join(format!("recipe-{part}.json"));
    write(
        &path,
        &json!({"version":1,"target":3,"products":[{
            "id":1,"kind":2,"version":1,"dependencies":[],"cooked":identity,"replaceable":part==2
        }]}),
    )?;
    Ok(json!({"id":part,"list":path}))
}

#[test]
fn optional_compression_preserves_reuse_and_can_return_to_raw() -> Result<()> {
    let temp = Temp::new("paged")?;
    let root = &temp.0;
    let store = root.join("objects");
    fs::create_dir(&store)?;
    let manifest = root.join("game/Cargo.toml");
    create_player(root, &manifest)?;
    let notices = root.join("approved.txt");
    fs::write(&notices, "Synthetic fixture")?;
    let profile = root.join("policy.json");
    let plan = root.join("release.json");
    let seed = publish::random_key()?;
    let key = publish::random_key()?;
    let public = blake3::Hash::from_bytes(publish::public_key(&seed)?);
    let policy = |revision| {
        write(
            &profile,
            &json!({
                "version":1,"game":9,"target":3,"revision":revision,"protection":"encrypted",
                "publisher":public.to_hex().as_str()
            }),
        )
    };
    let mut recipe = json!({
        "version":1,"game":9,"store":store,"manifest":manifest,
        "bin":"fixture","features":["shipping"],"notices":notices,
        "groups":[list(root, 1, &vec![42; 2 * taktvale_pack::PAGE])?,list(root, 2, b"small")?]
    });
    let command = |args: &[&Path], ok| call("package-release", args, &[&*seed, &*key], ok);
    let first = root.join("first");
    policy(1)?;
    for bad in [
        json!(null),
        json!(true),
        json!("all"),
        json!({"paged":null}),
    ] {
        recipe["compression"] = bad;
        write(&plan, &recipe)?;
        command(&[&profile, &plan, &first], false)?;
        assert!(!first.exists());
    }
    recipe["compression"] = json!("paged");
    write(&plan, &recipe)?;
    let rejected = command(&[&profile, &plan, &first], false)?;
    assert_eq!(rejected["cause"], "missing paged player reader");
    assert!(!first.exists());
    let pack = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../formats/pack");
    let package = fs::read_to_string(&manifest)?;
    fs::write(
        &manifest,
        format!(
            "{package}paged=['taktvale-pack/compression']\n[dependencies]\ntaktvale-pack={{path={},features=['protection']}}\n",
            serde_json::to_string(&pack)?
        ),
    )?;
    ensure!(
        Command::new("cargo")
            .current_dir(root.join("game"))
            .env_remove("CARGO")
            .args(["generate-lockfile", "--offline"])
            .status()?
            .success()
    );
    let rejected = command(&[&profile, &plan, &first], false)?;
    assert_eq!(
        rejected["cause"],
        "player pack reader lacks compression or protection"
    );
    assert!(!first.exists());
    recipe["features"] = json!(["shipping", "paged"]);
    write(&plan, &recipe)?;
    let compressed = command(&[&profile, &plan, &first], true)?;
    assert_eq!(compressed["paged"], json!([1]));
    assert_eq!(
        compressed["audited_product_bytes"],
        2 * taktvale_pack::PAGE + 5
    );
    let old = first.join("Taktvale");
    let flag = Path::new("--previous");
    policy(2)?;
    let second = root.join("second");
    let repeated = command(
        &[&profile, &plan, flag, Path::new("1"), &old, &second],
        true,
    )?;
    assert_eq!(repeated["paged"], json!([1]));
    assert_eq!(repeated["reused"], json!([1, 2]));
    assert_eq!(repeated["update"]["files"], json!(["catalog.tvset"]));
    policy(3)?;
    recipe["compression"] = json!("none");
    write(&plan, &recipe)?;
    let third = root.join("third");
    let raw = command(
        &[
            &profile,
            &plan,
            flag,
            Path::new("2"),
            &second.join("Taktvale"),
            &third,
        ],
        true,
    )?;
    assert_eq!(raw["paged"], json!([]));
    assert_eq!(raw["sealed"], json!([1]));
    assert_eq!(raw["reused"], json!([2]));
    assert!(raw["install_bytes"].as_u64() > compressed["install_bytes"].as_u64());
    policy(4)?;
    recipe["compression"] = json!("paged");
    write(&plan, &recipe)?;
    let keep = command(
        &[
            &profile,
            &plan,
            flag,
            Path::new("3"),
            &third.join("Taktvale"),
            &root.join("fourth"),
        ],
        true,
    )?;
    assert_eq!(keep["paged"], json!([]));
    assert_eq!(keep["reused"], json!([1, 2]));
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
    let stable = list(root, 1, &vec![5; 2 << 20])?;
    let changing = list(root, 2, b"before")?;
    let mut recipe = json!({"version":1,"game":9,"store":store,"manifest":manifest,
        "bin":"fixture","features":["shipping"],"notices":notices,"groups":[changing,stable]});
    write(&profile, &policy(7))?;
    write(&plan, &recipe)?;
    let a = root.join("initial");
    let old = a.join("Taktvale");
    let publish = "package-release";
    for bad in [Value::Null, json!("true"), json!(1)] {
        let mut invalid = recipe.clone();
        invalid["omit_caller_locations"] = bad;
        write(&plan, &invalid)?;
        call(publish, &[&profile, &plan, &a], signing, false)?;
        assert!(!a.exists());
    }
    for bad in [Value::Null, json!(root.join("missing settings")), json!({})] {
        let mut invalid = recipe.clone();
        invalid["code_signing"] = bad;
        write(&plan, &invalid)?;
        call(publish, &[&profile, &plan, &a], signing, false)?;
        assert!(!a.exists());
    }
    for bad in [
        json!(["--all-features"]),
        json!(["a,b"]),
        json!(["dep/x"]),
        json!(["shipping", "shipping"]),
    ] {
        let mut invalid = recipe.clone();
        invalid["features"] = bad;
        write(&plan, &invalid)?;
        let failure = call(publish, &[&profile, &plan, &a], &[], false)?;
        assert_eq!(failure["cause"], "invalid or duplicate player feature");
        assert!(!a.exists());
    }
    // A bad dependency graph must fail before even inspecting a player manifest.
    let recipe2 = root.join("recipe-2.json");
    let mut broken_list: Value = serde_json::from_slice(&fs::read(&recipe2)?)?;
    broken_list["products"][0]["replaceable"] = json!(false);
    broken_list["products"][0]["dependencies"] = json!([2]);
    write(&recipe2, &broken_list)?;
    let mut no_player = recipe.clone();
    no_player["manifest"] = json!(root.join("missing/Cargo.toml"));
    write(&plan, &no_player)?;
    let failure = call(publish, &[&profile, &plan, &a], &[], false)?;
    assert_eq!(failure["cause"], "missing dependency 2");
    assert!(!a.exists());
    list(root, 2, b"before")?;
    write(&plan, &recipe)?;
    let marker = root.join("simulate-edit");
    fs::write(&marker, [])?;
    let failure = call(publish, &[&profile, &plan, &a], signing, false)?;
    assert_eq!(failure["cause"], "pack list changed during build");
    assert!(!a.exists());
    fs::remove_file(marker)?;
    list(root, 2, b"before")?;
    let first = call(publish, &[&profile, &plan, &a], signing, true)?;
    assert!(first.get("code_signature").is_none());
    depots::verify(&profile, &a, reading)?;
    assert_eq!(first["sealed"], json!([1, 2]));
    assert_eq!(first["omit_caller_locations"], false);
    assert_eq!(first["reused"], json!([]));
    let original = inventory(&old)?;
    #[cfg(unix)]
    check_modes(&old)?;
    assert_eq!(original.len(), 5);
    call("check-package", &[&profile, &old], reading, true)?;
    let disabled = call(
        "make-mod-kit",
        &[&profile, &old, Path::new("2"), &root.join("no kit")],
        &[],
        false,
    )?;
    assert_eq!(disabled["cause"], "mods disabled");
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
    list(root, 2, b"after!")?;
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
    reject_substitution(&profile, "7", &old, &b, "catalog.tvset", &[])?;
    reject_invalid_updates(&apply, reading, &full)?;
    let result = call(update, &apply, reading, true)?;
    assert_eq!(result["install_bytes"], second["install_bytes"]);
    assert_eq!(inventory(&applied)?, expected);
    #[cfg(unix)]
    check_modes(&applied)?;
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
    reject_substitution(
        &profile,
        "9",
        &c.join("Taktvale"),
        &player_only,
        &player,
        reading,
    )?;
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
        for mode in [0o644, 0o775, 0o757] {
            fs::set_permissions(revised.join(&player), fs::Permissions::from_mode(mode))?;
            let rejected = call("check-package", &[&profile, &revised], reading, false)?;
            assert_eq!(rejected["cause"], "invalid player permissions");
        }
    }

    check_mod_updates(root, policy(11), recipe, changing, signing)
}

fn check_mod_updates(
    root: &Path,
    mut signed: Value,
    mut recipe: Value,
    changing: Value,
    signing: &[&[u8; 32]; 2],
) -> Result<()> {
    let publish = "package-release";
    let [authority, key] = *signing;
    let profile = root.join("policy.json");
    let plan = root.join("release.json");
    let notices = root.join("approved.txt");
    let store = Store::open(&root.join("objects"))?;
    let mods = publish::random_key()?;
    signed["mod_publisher"] = json!(
        blake3::Hash::from_bytes(publish::public_key(&mods)?)
            .to_hex()
            .as_str()
    );
    signed["protection"] = json!("signed");
    recipe["preset"] = json!("signed_mods");
    mods::add_leaves(root)?;
    write(&profile, &signed)?;
    let d = root.join("signed");
    recipe["groups"] = json!([changing, changing]);
    write(&plan, &recipe)?;
    call(publish, &[&profile, &plan, &d], &[authority], false)?;
    assert!(!d.exists());
    recipe["groups"] = json!([changing]);
    write(&plan, &recipe)?;
    let signed_mods = call(publish, &[&profile, &plan, &d], &[authority], true)?;
    assert_eq!(signed_mods["settings"]["preset"], "signed_mods");
    let shipped = d.join("Taktvale");
    call("check-package", &[&profile, &shipped], &[], true)?;
    let signed_mod = mods::workflow(
        &root.join("signed mods"),
        &profile,
        &shipped,
        authority,
        &[&mods],
        &[],
    )?;
    list(root, 3, b"replacement")?;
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
    let misplaced = shipped.join("overlay.tvseal");
    let mut invalid = mod_args;
    invalid[5] = &misplaced;
    let rejected = call("seal-group-mod", &invalid, &[&mods], false)?;
    assert_eq!(rejected["cause"], "keep mods outside the installation");
    assert!(!misplaced.exists());
    invalid = mod_args;
    invalid[4] = Path::new("99");
    let rejected = call("seal-group-mod", &invalid, &[&mods], false)?;
    assert_eq!(rejected["cause"], "unknown catalog group");
    call("check-package", &[&profile, &shipped], &[], true)?;
    call("seal-group-mod", &mod_args, &[authority], false)?;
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
        &[authority],
        true,
    )?;
    assert_eq!(
        update["update"]["files"],
        json!(["NOTICES.txt", "catalog.tvset", "group-00000003.tvseal"])
    );
    assert_eq!(update["sealed"], json!([3]));
    assert_eq!(update["reused"], json!([2]));
    reject_substitution(&profile, "11", &shipped, &e, "NOTICES.txt", &[])?;
    signed_mod.stale(&profile, &e.join("Taktvale"), &[], &[&mods])?;

    let encrypted = root.join("encrypted");
    signed["revision"] = json!(13);
    signed["protection"] = json!("encrypted");
    write(&profile, &signed)?;
    call(publish, &[&profile, &plan, &encrypted], signing, false)?;
    assert!(!encrypted.exists());
    recipe["preset"] = json!("encrypted_mods");
    write(&plan, &recipe)?;
    let encrypted_mods = call(publish, &[&profile, &plan, &encrypted], signing, true)?;
    assert_eq!(encrypted_mods["settings"]["preset"], "encrypted_mods");
    assert_eq!(encrypted_mods["omit_caller_locations"], true);
    let encrypted_mod = mods::workflow(
        &root.join("encrypted mods"),
        &profile,
        &encrypted.join("Taktvale"),
        authority,
        &[&mods, key],
        &[key],
    )?;
    let latest = root.join("same data");
    signed["revision"] = json!(14);
    write(&profile, &signed)?;
    let tail = call(
        publish,
        &[
            &profile,
            &plan,
            Path::new("--previous"),
            Path::new("13"),
            &encrypted.join("Taktvale"),
            &latest,
        ],
        signing,
        true,
    )?;
    assert_eq!(tail["update"]["files"], json!(["catalog.tvset"]));
    assert_eq!(tail["reused"], json!([2, 3]));
    let current = latest.join("Taktvale");
    encrypted_mod.stale(&profile, &current, &[key], &[&mods, key])?;
    let encrypted_overlay = root.join("encrypted.tvseal");
    let mut encrypted_args = mod_args;
    encrypted_args[3] = &current;
    encrypted_args[5] = &encrypted_overlay;
    call("seal-group-mod", &encrypted_args, &[&mods, key], true)?;
    call("check-package", &[&profile, &current], &[key], true)?;
    Ok(())
}
