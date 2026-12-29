//! Exercise the packaging contract with a synthetic signature, without a key store.
use super::{Temp, call, create_player, list, write};
use anyhow::{Result, ensure};
use serde_json::json;
use std::{fs, path::Path, process::Command};
use taktvale_pack::release::publish;

const TOOL: &str = r#"
use std::{env, fs, io::{Read, Write}};
fn main() {
    assert_eq!(std::io::stdin().read(&mut [0]).unwrap(), 0);
    let args: Vec<_> = env::args().collect();
    let path = args.last().unwrap();
    let log = env::current_exe().unwrap().with_extension("events");
    let mut events = fs::OpenOptions::new().create(true).append(true).open(log).unwrap();
    let mut bytes = fs::read(path).unwrap();
    let thumbprint = &args[args.len() - 2];
    if args[1] == "sign" {
        events.write_all(b"S").unwrap();
        let nt = u32::from_le_bytes(bytes[60..64].try_into().unwrap()) as usize;
        let entry = nt + 24 + 112 + 4 * 8;
        let offset = bytes.len() as u32;
        bytes[entry..entry+4].copy_from_slice(&offset.to_le_bytes());
        bytes[entry+4] = 16;
        bytes.extend_from_slice(&[16,0,0,0,0,2,2,0,0x30,6]);
        bytes.extend_from_slice(&thumbprint.as_bytes()[..6]);
        fs::write(path, bytes).unwrap();
    } else {
        assert_eq!(args[1], "verify");
        events.write_all(b"V").unwrap();
        if !bytes.ends_with(&thumbprint.as_bytes()[..6]) {
            std::process::exit(2);
        }
    }
}
"#;

pub(super) fn tool(root: &Path) -> Result<std::path::PathBuf> {
    let tool = root.join("fixture tool.exe");
    let source = root.join("tool.rs");
    fs::write(&source, TOOL)?;
    ensure!(
        Command::new("rustc")
            .args(["--edition", "2024"])
            .arg(&source)
            .arg("-o")
            .arg(&tool)
            .status()?
            .success()
    );
    Ok(tool)
}

#[test]
fn sign_before_catalog_and_verify_both_old_and_staged_players() -> Result<()> {
    let temp = Temp::new("signing")?;
    let root = &temp.0;
    let tool = tool(root)?;
    let manifest = root.join("game/Cargo.toml");
    create_player(root, &manifest)?;
    let store = root.join("objects");
    fs::create_dir(&store)?;
    let notices = root.join("notices");
    fs::write(&notices, "Test notices")?;
    let settings = root.join("settings.json");
    let configure = |digit: &str| {
        write(
            &settings,
            &json!({
                "version":1,"tool":tool,"certificate_thumbprint":digit.repeat(40),
                "timestamp_url":"https://time.invalid/test"
            }),
        )
    };
    configure("a")?;
    let plan = root.join("plan.json");
    let mut recipe = json!({"version":1,"game":9,"store":store,"manifest":manifest,
        "bin":"fixture","features":["shipping"],"notices":notices,"code_signing":settings,
        "groups":[list(root,1,b"first")?]});
    write(&plan, &recipe)?;
    let seed = publish::random_key()?;
    let publisher = blake3::Hash::from_bytes(publish::public_key(&seed)?);
    let profile = root.join("profile.json");
    let revision = |n: u32| {
        write(
            &profile,
            &json!({"version":1,"game":9,"target":3,
        "revision":n,"protection":"signed","publisher":publisher.to_hex().as_str()}),
        )
    };
    revision(1)?;
    let earlier = root.join("earlier.json");
    fs::copy(&profile, &earlier)?;
    let first = root.join("first");
    let publish = "package-release";
    let a = call(publish, &[&profile, &plan, &first], &[&seed], true)?;
    assert_eq!(a["code_signature"]["reused"], false);
    revision(2)?;
    list(root, 1, b"second")?;
    let old = first.join("Taktvale");
    let next = root.join("next");
    let update = |dest: &Path, ok: bool| {
        call(
            publish,
            &[
                &profile,
                &plan,
                Path::new("--previous"),
                Path::new("1"),
                &old,
                dest,
            ],
            &[&seed],
            ok,
        )
    };
    let b = update(&next, true)?;
    assert_eq!(b["code_signature"]["reused"], true);
    assert_eq!(
        b["update"]["files"],
        json!(["catalog.tvset", "group-00000001.tvseal"])
    );
    let restored = next.join("install test/Taktvale");
    let file = restored.join("player.exe");
    let report = call("check-code-signature", &[&settings, &file], &[], true)?;
    call(
        "check-code-signature",
        &[Path::new("settings.json"), &file],
        &[],
        false,
    )?;
    for invalid in [
        json!({"tool":"relative.exe"}),
        json!({"extra":true}),
        json!({"tool":manifest}),
    ] {
        let mut spec: serde_json::Value = serde_json::from_slice(&fs::read(&settings)?)?;
        spec.as_object_mut()
            .unwrap()
            .extend(invalid.as_object().unwrap().clone());
        write(&settings, &spec)?;
        call("check-code-signature", &[&settings, &file], &[], false)?;
        configure("a")?;
    }
    fs::write(&settings, vec![b' '; 8193])?;
    call("check-code-signature", &[&settings, &file], &[], false)?;
    configure("a")?;
    assert_eq!(report["blake3_256"], a["code_signature"]["blake3_256"]);
    call("audit-package", &[&profile, &restored], &[], true)?;
    assert_eq!(fs::read(tool.with_extension("events"))?, b"SVVVV");
    let layout = root.join("depot.json");
    let mut map = json!({"version":1,"app":100,"game":9,"target":3,"primary":101,
        "depots":[{"id":101,"groups":[]},{"id":102,"groups":[1]}]});
    let args = &[&*profile, &*layout, &*next, Path::new("preview")];
    write(&layout, &map)?;
    call("prepare-depots", args, &[], false)?;
    map["code_signing"] = json!(settings);
    write(&layout, &map)?;
    let preview = call("prepare-depots", args, &[], true)?;
    assert_eq!(preview["code_signature_verified"], true);
    assert_eq!(preview, call("check-depots", args, &[], true)?);
    let candidate = &[&*profile, &*layout, &*next, Path::new("candidate")];
    let ready = call("prepare-depots", candidate, &[], true)?;
    assert_eq!(ready["code_signature_verified"], true);
    assert_eq!(ready, call("check-depots", candidate, &[], true)?);
    let initial_settings = root.join("initial-signing.json");
    fs::copy(&settings, &initial_settings)?;
    let initial_plan = root.join("initial-depots.json");
    map["code_signing"] = json!(initial_settings);
    write(&initial_plan, &map)?;
    let prepare_both = |policy: &Path, plan: &Path, package: &Path| {
        let mut args = [policy, plan, package, Path::new("preview")];
        call("prepare-depots", &args, &[], true)?;
        args[3] = Path::new("candidate");
        call("prepare-depots", &args, &[], true)
    };
    let baseline = prepare_both(&earlier, &initial_plan, &first)?;
    let record = root.join("job.json");
    let check = |package: &Path, report: &serde_json::Value, ok| {
        write(&record, &super::delivery::fixture(&baseline, report))?;
        call(
            "check-delivery",
            &[
                &earlier,
                &initial_plan,
                &first,
                &profile,
                &layout,
                package,
                &record,
            ],
            &[],
            ok,
        )
    };
    check(&next, &ready, true)?;
    configure("b")?;
    call("check-depots", args, &[], false)?;
    call("check-depots", candidate, &[], false)?;
    write(
        &settings,
        &json!({
            "version":1,"tool":tool,"certificate_thumbprint":"b".repeat(40),
            "previous_certificate_thumbprint":"a".repeat(40),
            "timestamp_url":"https://time.invalid/test"
        }),
    )?;
    let renewed = update(&root.join("renewed"), true)?;
    let renewed_root = root.join("renewed");
    let candidate = prepare_both(&profile, &layout, &renewed_root)?;
    assert_eq!(
        check(&renewed_root, &candidate, false)?["cause"],
        "different platform signing identities"
    );
    assert_eq!(renewed["code_signature"]["reused"], false);
    assert_eq!(
        renewed["update"]["files"],
        json!(["catalog.tvset", "group-00000001.tvseal", "player.exe"])
    );
    let failed = root.join("failed");
    configure("b")?;
    fs::write(root.join("game/src/main.rs"), "fn main() {}")?;
    assert_eq!(
        update(&failed, false)?["cause"],
        "code signature Verify reported warnings (exit 2)"
    );
    configure("a")?;
    let changed = update(&root.join("changed"), true)?;
    assert_eq!(changed["code_signature"]["reused"], false);
    assert_eq!(changed["update"]["files"], renewed["update"]["files"]);
    recipe.as_object_mut().unwrap().remove("code_signing");
    write(&plan, &recipe)?;
    assert!(
        update(&failed, false)?["cause"]
            .as_str()
            .unwrap()
            .contains("previous player was signed")
    );
    assert!(!failed.exists());
    Ok(())
}
