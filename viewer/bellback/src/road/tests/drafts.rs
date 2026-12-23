use super::*;

fn command(parts: &[&str]) -> Result<Value> {
    crate::run(&parts.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

#[test]
fn draft_matches_the_installed_route_including_carry_and_clock() -> Result<()> {
    let scratch = Sandbox::new("sources")?;
    let path = scratch.0.join("Low Tide");
    let dir = path.to_str().unwrap();
    let project = command(&["road", "new", dir])?;
    assert_eq!(project["clip"], "first-flame.json");
    let scene = fs::read(path.join("scene.json"))?;
    let file = fs::read(path.join("campaign.json"))?;
    let info = command(&["road", "check", dir])?;
    assert_eq!(info["ok"], true);
    assert_eq!(info["completed_paths"], 3);
    assert_eq!(info["maps"].as_array().unwrap().len(), 5);
    assert_eq!(info["draft"]["scene_sha256"], digest(&scene));
    assert_eq!(info["draft"]["campaign_sha256"], digest(&file));

    let source = Book::read_project(&file)?;
    let expanded = scratch.0.join("chapters");
    fs::create_dir(&expanded)?;
    for (name, bytes) in source.project_files() {
        files::write(&expanded, &name, &bytes)?;
    }
    let installed = files::load(&expanded, &Scene::read(&scene)?.landmarks)?;
    let output = scratch.0.join("recorded");
    let route = "wharf,cedars";
    practice(
        Road::new(Progress::new(&installed)),
        &Tour::read(route, None)?,
        0,
        &output,
    )?;
    let recorded = output.join("attempt-02-cedars/save.json");
    let direct = command(&["--campaign", dir, "--route", route, "inspect", "mill"])?;
    assert_eq!(direct["draft"]["chapter"], "cedars");
    assert_eq!(direct["draft"]["route"], route);
    assert_eq!(direct["draft"]["book"], installed.id());
    assert!(direct["world_tick"].is_string());
    let from_disk = command(&[
        "--save",
        recorded.to_str().unwrap(),
        "--scene",
        path.join("scene.json").to_str().unwrap(),
        "inspect",
        "mill",
    ])?;
    let mut report = direct;
    report.as_object_mut().unwrap().remove("draft");
    assert_eq!(report, from_disk);
    let plan = command(&["--route", "wharf", "--campaign", dir, "plan"])?;
    assert_eq!(plan["draft"]["chapter"], "wharf");
    assert_eq!(plan["draft"]["scene_sha256"], digest(&scene));
    assert_eq!(fs::read_dir(&path)?.count(), 3);
    assert_eq!(fs::read(path.join("scene.json"))?, scene);
    assert_eq!(fs::read(path.join("campaign.json"))?, file);
    Ok(())
}

#[test]
fn edits_are_seen_immediately_and_bad_sources_never_fall_back_to_a_sample() -> Result<()> {
    let scratch = Sandbox::new("edited")?;
    let path = scratch.0.join("edited");
    let dir = path.to_str().unwrap();
    command(&["road", "new", dir])?;
    for flags in [
        vec!["--campaign", dir],
        vec!["--route", "wharf"],
        vec!["--campaign", dir, "--route", "wharf", "--save", "save.json"],
        vec![
            "--campaign",
            dir,
            "--route",
            "wharf",
            "--scene",
            "scene.json",
        ],
        vec!["--campaign", dir, "--route", "wharf", "--project", dir],
        vec!["--campaign", dir, "--route", "wharf,,cedars"],
        vec!["--campaign", dir, "--route", "cedars"],
    ] {
        let mut args = flags;
        args.push("plan");
        assert!(command(&args).is_err());
    }
    let run = || {
        command(&[
            "--campaign",
            dir,
            "--route",
            "wharf",
            "inspect",
            "first-flame",
        ])
    };
    let before = run()?;
    let file = path.join("scene.json");
    let mut scene: Value = serde_json::from_slice(&fs::read(&file)?)?;
    scene["landmarks"][0]["signal"]["delay_ticks"] = json!(36);
    fs::write(&file, serde_json::to_vec(&scene)?)?;
    assert!(command(&["road", "new", dir]).is_err());
    let after = run()?;
    assert_ne!(
        before["draft"]["scene_sha256"],
        after["draft"]["scene_sha256"]
    );
    assert_eq!(before["draft"]["book"], after["draft"]["book"]);
    assert_eq!(before["trace"], after["trace"]);
    assert_eq!(before["state"], after["state"]);
    let phase = |r: &Value| r["expedition"]["landmarks"][0]["signal"]["phase"].clone();
    assert_eq!(phase(&before), "active");
    assert_eq!(phase(&after), "waiting");
    scene["landmarks"][2]["land_seed"] = json!(0);
    fs::write(&file, serde_json::to_vec(&scene)?)?;
    assert!(command(&["road", "check", dir]).is_err());
    assert!(run().is_err());
    Ok(())
}

#[test]
fn a_failed_chapter_is_viewable_only_under_its_own_name() -> Result<()> {
    let scratch = Sandbox::new("stranded")?;
    let path = scratch.0.join("attempt");
    let dir = path.to_str().unwrap();
    command(&["road", "new", dir])?;
    let file = path.join("campaign.json");
    let mut book: Value = serde_json::from_slice(&fs::read(&file)?)?;
    let m = &mut book["missions"][0]["mission"];
    m["ticks"] = json!(2);
    m["controls"] = json!([]);
    fs::write(&file, serde_json::to_vec(&book)?)?;
    let report = command(&["road", "check", dir])?;
    assert_eq!(report["ok"], false);
    let first = command(&["--campaign", dir, "--route", "wharf", "inspect", "2"])?;
    assert_eq!(first["boundary"], 2);
    assert_eq!(first["draft"]["chapter"], "wharf");
    let e = command(&["--campaign", dir, "--route", "wharf,cedars", "plan"]).unwrap_err();
    assert!(e.to_string().contains("stopped at wharf"));
    Ok(())
}

#[test]
fn high_water_marks_cast_starts_without_inventing_skipped_phases() -> Result<()> {
    let scratch = Sandbox::new("phases")?;
    let path = scratch.0.join("High Water");
    let dir = path.to_str().unwrap();
    assert!(command(&["road", "new", dir, "--phases", "--phases"]).is_err());
    assert!(!path.exists());
    let starter = command(&["road", "new", dir, "--phases"])?;
    assert_eq!(starter["clip"], "rising-water.json");
    assert!(command(&["road", "check", dir, "--phases"]).is_err());
    assert_eq!(command(&["road", "check", dir])?["completed_paths"], 3);
    let route = "wharf,cedars,lighthouse";
    let plan = || command(&["--campaign", dir, "--route", route, "plan"]);
    let first = plan()?;
    assert_eq!(first["scene"]["indicators"], true);
    let changes = &first["take"]["boundaries"]["phases"];
    assert_eq!(changes[0]["phase"], 0);
    assert_eq!(
        changes[1],
        json!({"boundary":1607,"entry_hp":960,"kind":"ripple","phase":1,"slot":2})
    );
    assert_eq!(
        changes[2],
        json!({"boundary":2217,"entry_hp":284,"kind":"crash","phase":2,"slot":1})
    );
    let moment = command(&[
        "--campaign",
        dir,
        "--route",
        route,
        "inspect",
        "rising-water",
    ])?;
    assert_eq!(moment["boundary"], 1703);
    assert_eq!(moment["fight"]["boss"]["rotation"]["phase"], 1);
    assert_eq!(moment["fight"]["boss"]["cast"]["index"], 2);
    let clip = path.join("rising-water.json");
    command(&[
        "--campaign",
        dir,
        "--route",
        route,
        "clip-plan",
        clip.to_str().unwrap(),
    ])?;
    let file = path.join("campaign.json");
    let mut book: Value = serde_json::from_slice(&fs::read(&file)?)?;
    let chapter = book["missions"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|m| m["chapter"] == "lighthouse")
        .unwrap();
    chapter["mission"]["boss"]["phases"]["shifts"][1]["at_hp"] = json!(1159);
    fs::write(&file, serde_json::to_vec(&book)?)?;
    let revised = plan()?;
    let shots = revised["shots"].as_array().unwrap();
    let row = |name: &str| shots.iter().find(|s| s["id"] == name).unwrap();
    assert_eq!(row("rising-water")["status"], "missing_event");
    assert_eq!(row("breakwater")["boundary"], 1607 + 79);
    assert_ne!(revised["draft"]["book"], first["draft"]["book"]);
    Ok(())
}

#[test]
fn a_verified_product_can_take_over_an_in_progress_directory_and_capture() -> Result<()> {
    let scratch = Sandbox::new("product")?;
    let path = scratch.0.join("Project");
    let dir = path.to_str().unwrap();
    command(&["road", "new", dir, "--phases"])?;
    let scene = path.join("scene.json");
    let scene = scene.to_str().unwrap();
    let original = Book::read_project(&fs::read(path.join("campaign.json"))?)?;
    let raw = taktvale_expedition::book::cook(&original).map_err(anyhow::Error::msg)?;
    let id = taktvale_expedition::identity(&raw);
    let product = scratch.0.join("high water.tvb");
    files::write(&scratch.0, "high water.tvb", &raw)?;
    let file = product.to_str().unwrap();
    let chapters = scratch.0.join("chapters");
    fs::create_dir(&chapters)?;
    for (name, data) in original.project_files() {
        files::write(&chapters, &name, &data)?;
    }
    let preview = command(&[
        "--campaign",
        dir,
        "--route",
        "wharf,cedars",
        "inspect",
        "mill",
    ])?;
    let mut shot = command(&[
        "--book",
        file,
        &id,
        "--scene",
        scene,
        "--route",
        "wharf,cedars",
        "inspect",
        "mill",
    ])?;
    assert_eq!(shot["draft"]["file_blake3_256"], id);
    shot["draft"]["campaign_sha256"] = preview["draft"]["campaign_sha256"].clone();
    shot["draft"]
        .as_object_mut()
        .unwrap()
        .remove("file_blake3_256");
    assert_eq!(shot, preview);
    let old = scratch.0.join("held");
    let resumed = scratch.0.join("resume");
    let reference = scratch.0.join("direct");
    let src = chapters.to_str().unwrap();
    let route = "wharf,cedars,lighthouse";
    command(&[
        "road",
        "practice",
        src,
        "wharf",
        old.to_str().unwrap(),
        "--scene",
        scene,
        "--stop",
        "29",
    ])?;
    command(&[
        "road",
        "practice",
        "--book",
        file,
        &id,
        route,
        resumed.to_str().unwrap(),
        "--scene",
        scene,
        "--resume",
        old.to_str().unwrap(),
    ])?;
    command(&[
        "road",
        "practice",
        src,
        route,
        reference.to_str().unwrap(),
        "--scene",
        scene,
    ])?;
    for path in [
        "progress.json",
        "resume.json",
        "attempt-03-lighthouse/save.json",
    ] {
        assert_eq!(
            fs::read(reference.join(path))?,
            fs::read(resumed.join(path))?
        );
    }
    let bad = scratch.0.join("rejected");
    assert!(
        command(&[
            "road",
            "practice",
            "--book",
            file,
            &"0".repeat(64),
            "wharf",
            bad.to_str().unwrap()
        ])
        .is_err()
    );
    assert!(!bad.exists());
    assert!(command(&["--book", file, &id, "--route", "wharf", "plan"]).is_err());
    assert!(
        command(&[
            "--book",
            file,
            &id,
            "--campaign",
            dir,
            "--route",
            "wharf",
            "plan"
        ])
        .is_err()
    );
    Ok(())
}
