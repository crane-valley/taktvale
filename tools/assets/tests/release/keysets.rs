use super::{Temp, call, create_player, inventory, list, write};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_pack::release::publish;

#[test]
fn vault_roles_rotate_and_audit_before_activation() -> Result<()> {
    let temp = Temp::new("managed keys")?;
    let root = &temp.0;
    let publishing = publish::random_key()?;
    let runtime = publish::random_key()?;
    let master = &[&*publishing, &*runtime];
    let set = root.join("keys");
    let args = &[Path::new("9"), Path::new("3"), Path::new("7"), &set];
    for invalid in [
        vec![&*publishing],
        vec![&*publishing, &*publishing],
        vec![&*publishing, &[0; 32]],
    ] {
        call("new-keyset", args, &invalid, false)?;
        ensure!(!set.exists());
    }
    let first = call("new-keyset", args, master, true)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for name in ["runtime.tvkey", "publisher.tvkey"] {
            assert_eq!(
                fs::metadata(set.join(name))?.permissions().mode() & 0o777,
                0o600
            );
        }
    }
    assert_eq!(first["authority"]["generation"], 1);
    assert_eq!(first["readback_verified"], true);
    let credentials = inventory(&set)?;
    ensure!(credentials.len() == 4);
    call("new-keyset", args, master, false)?;
    let trust = set.join("authority.json");
    let signer = set.join("publisher.tvkey");
    let reader = set.join("runtime.tvkey");
    let profile = set.join("profile.json");
    let plan = root.join("release.json");
    let manifest = root.join("game/Cargo.toml");
    let notices = root.join("approved.txt");
    let store = root.join("objects");
    fs::create_dir(&store)?;
    create_player(root, &manifest)?;
    fs::write(
        root.join("game/src/main.rs"),
        r#"fn main() {
        use std::io::Read;
        if std::env::args().any(|arg| arg == "--exit-early") { std::process::exit(7); }
        let mut message = [0u8; 72];
        let mut pipe = std::io::stdin().lock();
        pipe.read_exact(&mut message).unwrap();
        assert_eq!(pipe.read(&mut [0]).unwrap(), 0);
        assert!(std::env::var_os("CARGO_NET_OFFLINE").is_none());
    }"#,
    )?;
    let release = root.join("original");
    let build = Path::new("package-release");
    let inspect = Path::new("audit-package");
    let invoke = |key: &[u8; 32], file: &Path, args: &[&Path], ok| {
        let mut all = vec![trust.as_path(), file];
        all.extend_from_slice(args);
        call("with-keyset", &all, &[key], ok)
    };
    let publish = [build, &profile, &plan, &release];
    let input = |data: &[u8]| -> Result<()> {
        let group = list(root, 1, data)?;
        write(
            &plan,
            &json!({"version":1,"game":9,"store":store,"manifest":manifest,
            "bin":"fixture","features":["shipping"],"notices":notices,"groups":[group]}),
        )
    };
    input(b"first")?;
    fs::write(&notices, "BEGIN PRIVATE KEY")?;
    let flagged = invoke(&publishing, &signer, &publish, false)?;
    ensure!(flagged["error"].as_str().unwrap().contains("notices audit"));
    ensure!(!release.exists());
    fs::write(&notices, "Public notice https://example.test/users/credits")?;
    let mut partial = zeroize::Zeroizing::new(vec![41; (1 << 20) - 12]);
    partial.extend_from_slice(&publishing[..]);
    input(&partial)?;
    let blocked = invoke(&publishing, &signer, &publish, false)?;
    ensure!(
        blocked["cause"]
            .as_str()
            .unwrap()
            .contains("possible key material")
    );
    ensure!(
        blocked["error"]
            .as_str()
            .unwrap()
            .contains("group 1 product 1 audit window starting at byte 0")
    );
    ensure!(!release.exists());
    input(b"first")?;
    // The second product spans three windows and follows a five-byte product.
    let large = root.join("large");
    fs::write(&large, vec![12; (2 << 20) + 291])?;
    let (second, _) = taktvale_assets::Store::open(&store)?.register(&large)?;
    let list = root.join("recipe-1.json");
    let mut products: Value = serde_json::from_slice(&fs::read(&list)?)?;
    products["products"].as_array_mut().unwrap().push(json!({
        "id":2, "kind":2, "version":1, "dependencies":[], "cooked":second, "replaceable":false
    }));
    write(&list, &products)?;
    let expected = 5 + fs::metadata(&large)?.len();
    invoke(&runtime, &reader, &publish, false)?;
    invoke(&runtime, &signer, &publish, false)?;
    ensure!(!release.exists());
    let published = invoke(&publishing, &signer, &publish, true)?;
    assert_eq!(published["audited_product_bytes"], expected);
    let layout = root.join("layout.json");
    write(
        &layout,
        &json!({"version":1,"app":101,"game":9,"target":3,"primary":102,
        "depots":[{"id":102,"groups":[1]}]}),
    )?;
    let mut prepare = [
        Path::new("prepare-depots"),
        &profile,
        &layout,
        &release,
        Path::new("preview"),
    ];
    invoke(&publishing, &signer, &prepare, false)?;
    let mut denied = prepare;
    denied[3] = Path::new("invalid release path");
    let rejected = invoke(&publishing, &signer, &denied, false)?;
    assert_eq!(rejected["cause"], "wrong envelope identity, role or length");
    let mapped = invoke(&runtime, &reader, &prepare, true)?;
    assert_eq!(mapped["audited_product_bytes"], expected);
    prepare[0] = Path::new("check-depots");
    assert_eq!(invoke(&runtime, &reader, &prepare, true)?, mapped);
    let dir = release.join("Taktvale");
    let check = [inspect, &profile, &dir];
    let verified = invoke(&runtime, &reader, &check, true)?;
    assert_eq!(verified["audited_product_bytes"], expected);
    invoke(
        &runtime,
        &reader,
        &[Path::new("launch-package"), &profile, &dir, Path::new("--")],
        true,
    )?;
    let early = invoke(
        &runtime,
        &reader,
        &[
            Path::new("launch-package"),
            &profile,
            &dir,
            Path::new("--"),
            Path::new("--exit-early"),
        ],
        false,
    )?;
    ensure!(
        early["error"]
            .as_str()
            .unwrap()
            .contains("player process ended")
    );
    assert_eq!(early["cause"], "player exited unsuccessfully");
    invoke(&publishing, &signer, &check, false)?;
    invoke(&publishing, &reader, &check, false)?;
    for extra in ["extra.dll", "debug.pdb", "local.env"] {
        fs::write(dir.join(extra), "extra")?;
        invoke(&runtime, &reader, &check, false)?;
        fs::remove_file(dir.join(extra))?;
    }
    let mut revision: Value = serde_json::from_slice(&fs::read(&profile)?)?;
    let mod_profile = root.join("mods.json");
    let mut modified = revision.clone();
    modified["mod_publisher"] = json!(
        blake3::Hash::from_bytes(publish::public_key(&*publish::random_key()?)?)
            .to_hex()
            .as_str()
    );
    write(&mod_profile, &modified)?;
    let denied = invoke(
        &runtime,
        &reader,
        &[
            Path::new("launch-package"),
            &mod_profile,
            &dir,
            Path::new("--"),
        ],
        false,
    )?;
    assert_eq!(
        denied["cause"],
        "launch protocol does not carry a mod authority"
    );
    revision["revision"] = json!(8);
    let next = root.join("v8.json");
    write(&next, &revision)?;
    input(b"second")?;
    let changed = root.join("v8");
    let rev = Path::new("7");
    invoke(
        &publishing,
        &signer,
        &[
            build,
            &next,
            &plan,
            Path::new("--previous"),
            rev,
            &dir,
            &changed,
        ],
        true,
    )?;
    super::delivery::exercise(
        [&profile, &layout, &release],
        [&next, &layout, &changed],
        &mapped,
        |args, ok| invoke(&runtime, &reader, args, ok),
    )?;
    let installed = root.join("v8 restored");
    invoke(
        &runtime,
        &reader,
        &[
            Path::new("apply-update"),
            &next,
            rev,
            &dir,
            &changed.join("update"),
            &installed,
        ],
        true,
    )?;
    assert_eq!(
        inventory(&changed.join("Taktvale"))?,
        inventory(&installed.join("Taktvale"))?
    );
    let retired = root.join("retired.json");
    call("retire-keyset", &[&trust, &retired], &[], true)?;
    call("retire-keyset", &[&trust, &retired], &[], false)?;
    let repeat = root.join("retired-again.json");
    let already = call("retire-keyset", &[&retired, &repeat], &[], false)?;
    assert_eq!(already["cause"], "already retired");
    ensure!(!repeat.exists());
    call(
        "with-keyset",
        &[&retired, &reader, inspect, &profile, &dir],
        &[&runtime],
        false,
    )?;
    let missing = root.join("not installed");
    for command in [
        "check-package",
        "audit-package",
        "prepare-depots",
        "check-depots",
        "launch-package",
        "apply-update",
    ] {
        let mut args = vec![retired.as_path(), &reader, Path::new(command)];
        match command {
            "prepare-depots" | "check-depots" => {
                args.extend([&profile as &Path, &layout, &missing, Path::new("preview")])
            }
            "launch-package" => args.extend([&profile as &Path, &missing, Path::new("--")]),
            "apply-update" => args.extend([&next as &Path, rev, &missing, &missing, &missing]),
            _ => args.extend([&profile as &Path, &missing]),
        }
        let result = call("with-keyset", &args, &[], false)?;
        assert_eq!(result["cause"], "key generation retired");
    }
    let rotated = root.join("rotated");
    call("rotate-keyset", &[&retired, rev, &rotated], master, false)?;
    let pub2 = publish::random_key()?;
    let key2 = publish::random_key()?;
    let new = call(
        "rotate-keyset",
        &[&retired, Path::new("9"), &rotated],
        &[&pub2, &key2],
        true,
    )?;
    assert_eq!(new["authority"]["generation"], 2);
    assert_eq!(new["authority"]["retired_through"], 1);
    assert_ne!(
        new["authority"]["publisher"],
        first["authority"]["publisher"]
    );
    let trust2 = rotated.join("authority.json");
    let profile2 = rotated.join("profile.json");
    let target = root.join("v9");
    call(
        "with-keyset",
        &[&trust2, &reader, inspect, &profile, &dir],
        &[&runtime],
        false,
    )?;
    call(
        "with-keyset",
        &[
            &trust2,
            &rotated.join("publisher.tvkey"),
            build,
            &profile2,
            &plan,
            &target,
        ],
        &[&pub2],
        true,
    )?;
    let final_dir = target.join("Taktvale");
    let audit = [
        &trust2,
        &rotated.join("runtime.tvkey"),
        inspect,
        &profile2,
        &final_dir,
    ];
    call("with-keyset", &audit, &[&runtime], false)?;
    call("with-keyset", &audit, &[&key2], true)?;
    assert_eq!(credentials, inventory(&set)?);
    Ok(())
}
