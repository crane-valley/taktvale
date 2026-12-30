use super::*;

fn kit(dir: &Path) -> Result<capture::Capture> {
    let mut build = capture::Capture {
        product: "taktvale-alder".into(),
        target: "host".into(),
        compiler: "compiler".into(),
        flags: "flags".into(),
        profile: "release".into(),
        binary: digest(b"binary"),
        ..Default::default()
    };
    let stage = dir.join("kit");
    fs::create_dir(&stage)?;
    let mut files = Files::new();
    for name in ["LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md"] {
        fs::write(dir.join(name), name)?;
        fs::write(stage.join(name), name)?;
        files.insert(name.into(), digest(name.as_bytes()));
    }
    let exe = format!("{}{}", build.product, env::consts::EXE_SUFFIX);
    fs::write(stage.join(&exe), b"binary")?;
    files.insert(exe, build.binary.clone());
    let manifest = json!({"format":1,"alder_reach":{},"files":files,"target":build.target,"rustflags":build.flags,"rustc":build.compiler});
    fs::write(stage.join("kit.json"), serde_json::to_vec(&manifest)?)?;
    build.kit = Some(package::verify(dir, &stage, &build)?);
    Ok(build)
}

#[test]
fn a_manifest_does_not_override_measured_bytes_or_compiler_identity() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let stage = root.join("kit");
    let mut build = kit(&root)?;
    assert_eq!(
        build.kit.as_ref().unwrap()["files"]
            .as_object()
            .unwrap()
            .len(),
        5
    );
    build.binary = digest(b"different");
    assert!(package::verify(&root, &stage, &build).is_err());
    build.binary = digest(b"binary");
    build.compiler = "replaced".into();
    assert!(package::verify(&root, &stage, &build).is_err());
    build.compiler = "compiler".into();
    fs::write(root.join("NOTICE"), b"new")?;
    assert!(package::verify(&root, &stage, &build).is_err());
    fs::write(root.join("NOTICE"), b"NOTICE")?;
    fs::write(stage.join("extra.dll"), b"unexpected")?;
    assert!(package::verify(&root, &stage, &build).is_err());
    fs::remove_file(stage.join("extra.dll"))?;
    fs::remove_file(stage.join("LICENSE"))?;
    assert!(package::verify(&root, &stage, &build).is_err());
    Ok(())
}

#[test]
fn report_kind_format_and_damage_are_checked_before_use() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("record");
    let path = file.to_str().unwrap();
    let mut value = wrap("inventory", json!({"path":"before"}))?;
    fs::write(&file, serde_json::to_vec(&value)?)?;
    assert_eq!(load::<Value>(path, "inventory")?["path"], "before");
    assert!(load::<Value>(path, "capture").is_err());
    value["data"]["path"] = "after".into();
    fs::write(&file, serde_json::to_vec(&value)?)?;
    assert!(load::<Value>(path, "inventory").is_err());
    value["data"]["path"] = "before".into();
    value["format"] = 2.into();
    fs::write(&file, serde_json::to_vec(&value)?)?;
    assert!(load::<Value>(path, "inventory").is_err());
    Ok(())
}

#[test]
fn listing_requires_relative_tracked_files_and_preserves_unrelated_data() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    fs::write(root.join("keep"), "kept")?;
    for name in [
        "..",
        "/keep",
        "./keep",
        "a//keep",
        ".git/keep",
        "X:/keep",
        "a\\keep",
        "keep/",
        "",
    ] {
        assert!(file(&root, name).is_err());
    }
    assert_eq!(read(&file(&root, "keep")?)?, b"kept");
    Ok(())
}

#[test]
fn presentation_tracks_cameras_and_shader_outputs_separately_from_a_client_build() -> Result<()> {
    let mut capture = capture::Capture {
        product: "taktvale-alder".into(),
        ..Default::default()
    };
    let camera = "viewer/alder-reach/src/director.rs";
    capture.inputs.insert(camera.into(), digest(b"first"));
    let a = region::identities(&capture)?;
    capture
        .inputs
        .insert("action/src/mcp.rs".into(), digest(b"tools"));
    let b = region::identities(&capture)?;
    assert_ne!(a["build"], b["build"]);
    assert_eq!(a["presentation"], b["presentation"]);
    capture.inputs.insert(camera.into(), digest(b"second"));
    let c = region::identities(&capture)?;
    assert_ne!(b["presentation"], c["presentation"]);
    let shader = "viewer/alder-reach/village_fragment.dxil";
    capture.generated.insert(shader.into(), digest(b"code"));
    assert_ne!(
        c["presentation"],
        region::identities(&capture)?["presentation"]
    );
    assert!(region::compare(capture, Default::default()).is_err());
    Ok(())
}

#[test]
fn installing_a_different_view_changes_only_package_and_presentation() -> Result<()> {
    let mut captured = capture::Capture {
        product: "taktvale-alder".into(),
        kit: Some(json!({"files":{"cameras.json":digest(b"camera")},"verified_binary":"player"})),
        ..Default::default()
    };
    captured
        .inputs
        .insert("viewer/alder-reach/src/main.rs".into(), digest(b"player"));
    let a = region::identities(&captured)?;
    captured.kit.as_mut().unwrap()["verified_binary"] = json!("companion");
    assert_eq!(a["package"], region::identities(&captured)?["package"]);
    captured.kit.as_mut().unwrap()["files"]["cameras.json"] = json!(digest(b"moved"));
    let b = region::identities(&captured)?;
    assert_eq!(a["build"], b["build"]);
    assert_ne!(a["presentation"], b["presentation"]);
    assert_ne!(a["package"], b["package"]);
    Ok(())
}
