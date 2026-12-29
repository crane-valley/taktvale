use super::{Temp, call, write};
use anyhow::Result;
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_pack::release::publish;

fn authority() -> Result<String> {
    let seed = publish::random_key()?;
    Ok(blake3::Hash::from_bytes(publish::public_key(&seed)?)
        .to_hex()
        .to_string())
}

#[test]
fn settings_need_only_the_policy_and_plan_and_reject_conflicts() -> Result<()> {
    let temp = Temp::new("preset")?;
    let root = &temp.0;
    let profile = root.join("profile");
    let plan = root.join("plan");
    let policy = json!({"version":1,"game":2,"target":7,"revision":3,
        "protection":"signed","publisher":authority()?});
    let recipe = json!({"version":1,"game":2,"manifest":root.join("missing manifest"),
        "store":root.join("missing store"),"notices":root.join("missing notices"),
        "bin":"fixture","groups":[{"id":1,"list":root.join("missing list")}]});
    let preview = |p: &Value, r: &Value, valid| -> Result<Value> {
        write(&profile, p)?;
        write(&plan, r)?;
        call("release-settings", &[&profile, &plan], &[], valid)
    };
    let fingerprint = |key: &Value| {
        let bytes = blake3::Hash::from_hex(key.as_str().unwrap()).unwrap();
        json!(blake3::hash(bytes.as_bytes()).to_hex().as_str())
    };
    let ordinary = preview(&policy, &recipe, true)?;
    assert_eq!(ordinary["game"], 2);
    assert_eq!(ordinary["target"], 7);
    assert_eq!(ordinary["revision"], 3);
    assert_eq!(
        ordinary["settings"],
        json!({"preset":null,"protection":"signed",
        "mod_authority":"absent","publisher_blake3_256":fingerprint(&policy["publisher"]),
        "mod_publisher_blake3_256":null,"omit_caller_locations":false,"compression":"none",
        "code_signing_requested":false,"symbol_archive_requested":false})
    );
    let mut manual = recipe.clone();
    manual["compression"] = json!("paged");
    manual["omit_caller_locations"] = json!(true);
    let custom = preview(&policy, &manual, true)?;
    assert_eq!(custom["settings"]["compression"], "paged");
    assert_eq!(custom["settings"]["omit_caller_locations"], true);
    let help = call("release-help", &[], &[], true)?;
    let entries = help["presets"].as_array().unwrap();
    assert_eq!(entries.len(), 6);
    let mods = json!(authority()?);
    for (name, mode, allow, compression, omit) in [
        ("signed", "signed", false, "none", false),
        ("signed_mods", "signed", true, "none", false),
        ("encrypted", "encrypted", false, "none", true),
        ("encrypted_mods", "encrypted", true, "none", true),
        ("encrypted_paged", "encrypted", false, "paged", true),
        ("encrypted_paged_mods", "encrypted", true, "paged", true),
    ] {
        let mut profile = policy.clone();
        profile["protection"] = json!(mode);
        if allow {
            profile["mod_publisher"] = mods.clone();
        }
        let mut input = recipe.clone();
        input["preset"] = json!(name);
        input["code_signing"] = json!(root.join("missing settings"));
        input["symbol_archive"] = json!(root.join("missing archive"));
        let out = preview(&profile, &input, true)?;
        let authority_state = if allow { "required" } else { "forbidden" };
        let row = json!({"preset":name,"protection":mode,"mod_authority":authority_state,
            "compression":compression,"omit_caller_locations":omit});
        assert!(entries.contains(&row));
        let mut expected = row;
        expected["publisher_blake3_256"] = fingerprint(&policy["publisher"]);
        expected["mod_publisher_blake3_256"] = if allow {
            fingerprint(&mods)
        } else {
            Value::Null
        };
        expected["code_signing_requested"] = json!(true);
        expected["symbol_archive_requested"] = json!(true);
        assert_eq!(out["settings"], expected);
        assert!(!out.to_string().contains("missing"));
        assert!(
            !out.to_string()
                .contains(policy["publisher"].as_str().unwrap())
        );
        assert!(!out.to_string().contains(mods.as_str().unwrap()));
        if allow {
            let mut changed = profile.clone();
            changed["mod_publisher"] = json!(authority()?);
            assert_ne!(
                preview(&changed, &input, true)?["settings"]["mod_publisher_blake3_256"],
                out["settings"]["mod_publisher_blake3_256"]
            );
            assert_eq!(
                preview(&profile, &recipe, true)?["settings"]["mod_authority"],
                "present"
            );
        }
        input["compression"] = json!(compression);
        input["omit_caller_locations"] = json!(omit);
        assert_eq!(out, preview(&profile, &input, true)?);
        let mut conflict = input.clone();
        conflict["omit_caller_locations"] = json!(!omit);
        assert_eq!(
            preview(&profile, &conflict, false)?["cause"],
            "release plan conflicts with preset"
        );
        conflict = input.clone();
        conflict["compression"] = json!(if compression == "none" {
            "paged"
        } else {
            "none"
        });
        assert_eq!(
            preview(&profile, &conflict, false)?["cause"],
            "release plan conflicts with preset"
        );
        let mut wrong = profile.clone();
        wrong["protection"] = json!(if mode == "signed" {
            "encrypted"
        } else {
            "signed"
        });
        assert_eq!(
            preview(&wrong, &input, false)?["cause"],
            "preset requires a different protection mode"
        );
        if allow {
            profile.as_object_mut().unwrap().remove("mod_publisher");
        } else {
            profile["mod_publisher"] = mods.clone();
        }
        assert_eq!(
            preview(&profile, &input, false)?["cause"],
            "preset and mod authority disagree"
        );
    }
    for bad in [
        Value::Null,
        json!(false),
        json!("Signed"),
        json!({"signed":null}),
        json!(""),
    ] {
        let mut invalid = recipe.clone();
        invalid["preset"] = bad;
        assert_eq!(
            preview(&policy, &invalid, false)?["cause"],
            "invalid release plan"
        );
    }
    for (key, bad) in [
        ("compression", Value::Null),
        ("compression", json!(false)),
        ("compression", json!({"none":null})),
        ("omit_caller_locations", Value::Null),
        ("omit_caller_locations", json!("false")),
        ("omit_caller_locations", json!(0)),
    ] {
        let mut invalid = recipe.clone();
        invalid[key] = bad;
        assert_eq!(
            preview(&policy, &invalid, false)?["cause"],
            "invalid release plan"
        );
        invalid["preset"] = json!("signed");
        assert_eq!(
            preview(&policy, &invalid, false)?["cause"],
            "invalid release plan"
        );
    }
    let mut other = recipe.clone();
    other["game"] = json!(3);
    assert_eq!(
        preview(&policy, &other, false)?["cause"],
        "wrong plan version or game"
    );
    other = recipe;
    other["preset"] = json!("encrypted");
    preview(&policy, &other, false)?;
    let dest = root.join("candidate");
    let rejected = call("package-release", &[&profile, &plan, &dest], &[], false)?;
    assert_eq!(
        rejected["cause"],
        "preset requires a different protection mode"
    );
    assert!(!dest.exists());
    other["preset"] = json!("signed");
    let repeated = serde_json::to_string(&other)?.replacen('{', r#"{"preset":"signed","#, 1);
    fs::write(&plan, repeated)?;
    assert_eq!(
        call("release-settings", &[&profile, &plan], &[], false)?["cause"],
        "invalid release plan"
    );
    preview(&policy, &other, true)?;
    call(
        "release-settings",
        &[&profile, &plan, Path::new("extra")],
        &[],
        false,
    )?;
    assert_eq!(fs::read_dir(root)?.count(), 2);
    Ok(())
}

#[test]
fn invalid_managed_preset_fails_before_envelope_or_build_access() -> Result<()> {
    let temp = Temp::new("managed preset")?;
    let root = &temp.0;
    let set = root.join("set");
    let signer = publish::random_key()?;
    let runtime = publish::random_key()?;
    call(
        "new-keyset",
        &[Path::new("2"), Path::new("7"), Path::new("3"), &set],
        &[&*signer, &*runtime],
        true,
    )?;
    let plan = root.join("plan");
    write(
        &plan,
        &json!({"version":1,"game":2,"preset":"signed",
        "manifest":root.join("missing manifest"),"bin":"fixture","store":root.join("absent"),
        "notices":root.join("missing notices"),"groups":[]}),
    )?;
    let output = root.join("output");
    let rejected = call(
        "with-keyset",
        &[
            &set.join("authority.json"),
            &set.join("missing envelope"),
            Path::new("package-release"),
            &set.join("profile.json"),
            &plan,
            &output,
        ],
        &[],
        false,
    )?;
    assert_eq!(
        rejected["cause"],
        "preset requires a different protection mode"
    );
    assert!(!output.exists());
    Ok(())
}
