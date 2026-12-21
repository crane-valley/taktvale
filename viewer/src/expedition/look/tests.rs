use super::*;

#[test]
fn raw_choices_survive_a_change_of_quality() -> Result<()> {
    let p = Bundle::active();
    let mut base = p.describe();
    let q = p.edit("/look/quality", r#""lean""#)?;
    assert_eq!(q.describe()["gi"], "off");
    assert_eq!(q.describe()["bounces"], 0);
    let r = q.edit("/look/gi_levels", "2")?;
    assert_eq!(r.describe()["gi"], "on");
    assert_eq!(r.describe()["gi_levels"], 2);
    assert_eq!(r.describe()["bounces"], 1);
    assert!(r.edit("/look/gi", r#""off""#).is_err());
    let restored = r
        .edit("/look/gi_levels", "0")?
        .edit("/look/quality", r#""full""#)?;
    assert_eq!(restored.sources(), p.sources());
    base["hud"] = json!(false);
    assert!(p.check(&base).is_err());
    Ok(())
}

#[test]
fn one_field_per_source_keeps_all_other_lines_and_files() -> Result<()> {
    let p = Bundle::active();
    for (key, replacement, original) in [
        ("/wind/velocity_xz/1", "-1.875", "0.91"),
        ("/effects/emitters/cinders/rate_hz", "77", "27"),
        ("/cover/grass/height_m/1", "0.35", "0.346"),
        ("/look/light", r#""dusk""#, r#""day""#),
        ("/trees/fir/growth", "0.54", "1.0"),
    ] {
        let q = p.edit(key, replacement)?;
        let diff = p.diff(&q)?;
        let rows = diff["changes"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["path"], key);
        let before = p.sources();
        let after = q.sources();
        let mut changed = 0;
        for (name, text) in &before {
            let other = &after[name];
            assert_eq!(text.lines().count(), other.lines().count());
            changed += text
                .lines()
                .zip(other.lines())
                .filter(|(a, b)| a != b)
                .count();
        }
        assert_eq!(changed, 1);
        assert!(q.check(&p.describe()).is_err());
        assert_eq!(q.edit(key, original)?.sources(), before);
    }
    Ok(())
}
#[test]
fn edit_is_bounded_and_reuses_native_validation() -> Result<()> {
    let p = Bundle::active();
    for (key, bad) in [
        ("/look/gi_levels", "4"),
        ("/look/hud", "null"),
        ("/look/quality", r#""--effects""#),
        ("/look/boulder", "true"),
        ("/look/post", r#""unknown""#),
        ("/trees/maple/pruned", "[[1,2]]"),
        ("/cover/moss/threshold", "4"),
        ("/wind/attack_gain", "-1"),
        ("/effects/emitters/cinders/rate_hz", "10000000"),
        ("/effects/emitters/cinders", "{}"),
        ("/wind/velocity_xz/2", "3"),
        ("/wind/velocity_xz/0", "1e128"),
        ("trees/fir/growth", "0.6"),
        ("/../outside", "8"),
        ("/look", "0"),
        ("/look/version", "2"),
    ] {
        assert!(p.edit(key, bad).is_err(), "{key} {bad}");
    }
    assert!(p.edit("/wind/seed", &"1".repeat(2049)).is_err());
    assert!(View::read(br#"{"quality":"full","quality":"lean"}"#).is_err());
    Ok(())
}

#[test]
fn saved_bundle_validates_optional_geometry_and_refuses_overwrite() -> Result<()> {
    let mut pack = Bundle::active();
    pack.boulder = Some(Boulder::read(boulder::SLATE.to_vec())?);
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("look test {} {id}", std::process::id()));
    let row = pack.export(&dir)?;
    assert!(verify(&dir, &row)?);
    assert!(pack.export(&dir).is_err());
    let bare = pack.edit("/look/boulder", "false")?;
    assert_eq!(pack.diff(&bare)?["changes"].as_array().unwrap().len(), 2);
    let path = dir.join("boulder.obj");
    fs::remove_file(&path)?;
    assert!(verify(&dir, &row).is_err());
    for key in pack.sources().keys() {
        fs::remove_file(dir.join(format!("{key}.json")))?;
    }
    assert!(verify(&dir, &row).is_err());
    assert!(!verify(&dir, &json!({}))?);
    fs::remove_dir(&dir)?;
    Ok(())
}
