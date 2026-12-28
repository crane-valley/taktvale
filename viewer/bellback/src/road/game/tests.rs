use super::*;
mod passage;
use crate::road::{Road, Tour, practice};
use std::{fs, path::PathBuf};
use taktvale_expedition::book;

const VIEW: &[u8] = include_bytes!("../../../examples/reedglass.json");

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Result<Self> {
        let path =
            std::env::temp_dir().join(format!("Taktvale trip {name} {}", std::process::id()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_owned()
    }
    fn put(&self, name: &str, bytes: &[u8]) -> Result<String> {
        files::write(&self.0, name, bytes)?;
        Ok(self.path(name))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn run(args: &[&str]) -> Result<Value> {
    crate::run(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

#[test]
fn the_same_binary_view_can_be_pinned_separately_or_embedded() -> Result<()> {
    let root = Temp::new("views")?;
    let input = root.put("reeds.json", outline::REEDGLASS)?;
    let source = root.put("scene.json", VIEW)?;
    let file = root.path("Reed Glass.tvv");
    let schema = run(&["scene", "schema"])?;
    let receipt = run(&["scene", "cook", &source, &file])?;
    assert_eq!(schema["format"], receipt["format"]);
    assert_eq!(schema["select"], json!(["--view", "FILE", "ID"]));
    let id = receipt["file_blake3_256"].as_str().unwrap();
    let data = fs::read(&file)?;
    assert_eq!(receipt["format"], "TVVIEW01");
    assert_eq!(id, identity(&data));
    assert_eq!(receipt["source_blake3_256"], identity(VIEW));
    assert_eq!(
        run(&["scene", "inspect", &file, id])?["scene"],
        json!(Scene::read(VIEW)?)
    );
    assert!(run(&["scene", "cook", &source, &file]).is_err());
    assert_eq!(fs::read(&file)?, data);
    let edited = root.path("Editable.json");
    run(&["scene", "export", &file, id, &edited])?;
    assert!(run(&["scene", "export", &file, id, &edited]).is_err());
    assert_eq!(
        run(&["scene", "cook", &edited, &root.path("Copy.tvv")])?["file_blake3_256"],
        id
    );
    let game_path = root.path("Reeds.tvg");
    let product = run(&["road", "build", &input, &game_path, "--view", &file, id])?;
    let game_id = product["game"]["file_blake3_256"].as_str().unwrap();
    let bytes = fs::read(&game_path)?;
    let packed = game::open(&bytes, game_id).unwrap();
    assert_eq!(packed.scene, data);
    assert_eq!(packed.scene_id, id);
    assert_eq!(
        packed.product,
        book::cook(&outline::compose(outline::REEDGLASS)?).unwrap()
    );
    let book = root.put("Trip.tvb", packed.product)?;
    let book_id = &packed.product_id;
    let marker = ["--route", "lanterns,weir", "inspect", "waterline"];
    let frame = |prefix: &[&str]| -> Result<Value> {
        let mut result = run(&[prefix, &marker].concat())?;
        result.as_object_mut().unwrap().remove("draft");
        Ok(result)
    };
    let expected = frame(&["--book", &book, book_id, "--scene", &source])?;
    let direct = frame(&["--book", &book, book_id, "--view", &file, id])?;
    assert_eq!(direct, expected);
    assert_eq!(frame(&["--game", &game_path, game_id])?, expected);
    assert_eq!(
        run(&[
            "road", "inspect", "--book", &book, book_id, "--view", &file, id
        ])?,
        run(&[
            "road", "inspect", "--book", &book, book_id, "--scene", &source
        ])?
    );
    let new = root.path("Invalid.tvg");
    for args in [
        vec!["--view", &file, "plan"],
        vec!["--view", &file, book_id, "plan"],
        vec!["--view", &source, &identity(VIEW), "plan"],
        vec!["--scene", &file, "plan"],
        vec!["--scene", &source, "--view", &file, id, "plan"],
        vec!["--view", &file, id, "--scene", &source, "plan"],
        vec!["--view", &file, id, "--view", &file, id, "plan"],
        vec!["road", "build", &input, &new, "--view", &file, book_id],
        vec!["road", "build", &input, &new, "--scene", &file],
        vec![
            "road", "inspect", "--game", &game_path, game_id, "--view", &file, id,
        ],
    ] {
        assert!(run(&args).is_err(), "{args:?}");
    }
    assert!(!Path::new(&new).exists());
    let mut corrupt = data.clone();
    corrupt[8] |= 128;
    let invalid_game = game::cook(&packed.book, &corrupt).unwrap();
    assert!(decode(&invalid_game, &identity(&invalid_game)).is_err());
    Ok(())
}

#[test]
fn portable_game_retains_the_book_and_scene_for_each_native_view() -> Result<()> {
    let root = Temp::new("repeat")?;
    let plan = root.put("reeds.json", outline::REEDGLASS)?;
    let scene = root.put("visuals.json", VIEW)?;
    let file = root.path("A ferry trip.tvg");
    let test = run(&["road", "build", &plan, &file, "--scene", &scene])?;
    assert_eq!(test["completed_paths"], 2);
    let meta = &test["game"];
    let id = meta["file_blake3_256"].as_str().unwrap();
    assert_eq!(id, identity(&fs::read(&file)?));
    assert_eq!(meta["scene_blake3_256"], identity(VIEW));
    let plain = outline::compose(outline::REEDGLASS)?;
    let common = book::cook(&plain).unwrap();
    let src = root.put("campaign.tvb", &common)?;
    let book_id = identity(&common);
    assert_eq!(meta["book_blake3_256"], book_id);
    let mut state = run(&["road", "inspect", "--game", &file, id])?;
    assert_eq!(state["game"], *meta);
    state.as_object_mut().unwrap().remove("game");
    assert_eq!(
        state,
        run(&[
            "road", "inspect", "--book", &src, &book_id, "--scene", &scene
        ])?
    );

    let project = root.put("project.json", &serde_json::to_vec(&plain.project())?)?;
    let other = root.path("Alternate.tvg");
    run(&[
        "road",
        "build",
        "--project",
        &project,
        &other,
        "--scene",
        &scene,
    ])?;
    assert_eq!(fs::read(&file)?, fs::read(&other)?);
    let basic = run(&["road", "build", &plan, &root.path("Without scenery.tvg")])?;
    assert_eq!(meta["book_blake3_256"], basic["game"]["book_blake3_256"]);
    assert_ne!(meta["file_blake3_256"], basic["game"]["file_blake3_256"]);
    let mut explicit = run(&[
        "--book",
        &src,
        &book_id,
        "--scene",
        &scene,
        "--route",
        "lanterns,weir",
        "inspect",
        "waterline",
    ])?;
    let mut compact = run(&[
        "--game",
        &file,
        id,
        "--route",
        "lanterns,weir",
        "inspect",
        "waterline",
    ])?;
    assert_eq!(compact["draft"]["file_blake3_256"], id);
    compact.as_object_mut().unwrap().remove("draft");
    explicit.as_object_mut().unwrap().remove("draft");
    assert_eq!(explicit, compact);
    assert!(run(&["road", "build", &plan, &file]).is_err());
    assert_eq!(identity(&fs::read(&file)?), id);
    for args in [
        &["road", "inspect", "--game", &file, id, "--scene", &scene][..],
        &["road", "inspect", "--game", &file, &book_id],
        &[
            "--game", &file, id, "--route", "lanterns", "--scene", &scene, "plan",
        ],
        &["road", "open", &file, &book_id],
        &["road", "build", &plan, &root.path("Wrong.exe")],
    ] {
        assert!(run(args).is_err(), "{args:?}");
    }
    Ok(())
}

#[test]
fn rejected_inputs_and_a_lost_return_leave_no_release() -> Result<()> {
    let root = Temp::new("checks")?;
    let path = root.path("not ready.tvg");
    let scene = root.put("lighting.json", VIEW)?;
    let wrong = root.put("watch.json", outline::SAMPLE)?;
    assert!(run(&["road", "build", &wrong, &path, "--scene", &scene]).is_err());
    let mut plan: Value = serde_json::from_slice(outline::REEDGLASS)?;
    plan["valleys"][1]["chill_ticks"] = 30.into();
    let cold = root.put("cold.json", &serde_json::to_vec(&plan)?)?;
    let test = run(&["road", "build", &cold, &path, "--scene", &scene])?;
    assert_eq!(test["ok"], false);
    assert_eq!(test["paths"][0]["issue"]["outline_pointer"], "/chapters/1");
    plan["valleys"][1]["props"][7]["at"] = json!([26, 7]);
    let bad = root.put("bad.json", &serde_json::to_vec(&plan)?)?;
    let err = run(&["road", "build", &bad, &path]).unwrap_err();
    assert_eq!(
        err.downcast_ref::<crate::project::Problem>().unwrap().0["pointer"],
        "/valleys/1/props/7/at"
    );
    assert!(!Path::new(&path).exists());

    let source = outline::compose(outline::SAMPLE)?;
    for data in [b"{}".as_slice(), VIEW] {
        let broken = game::cook(&source, data).unwrap();
        assert!(decode(&broken, &identity(&broken)).is_err());
    }
    Ok(())
}

#[test]
fn dropped_game_skips_incomplete_runs_and_keeps_previous_attempts() -> Result<()> {
    let root = Temp::new("continue")?;
    let book = outline::compose(outline::REEDGLASS)?;
    let game = root.0.join("Game.tvg");
    let (first, path) = journeys::next(&game, &book)?;
    practice(first, &Tour::read("lanterns", Some(45))?, 0, &path)?;
    let before = fs::read(path.join("active.json"))?;
    let (_, crashed) = journeys::next(&game, &book)?;
    fs::create_dir(&crashed)?;
    let (second, next) = journeys::next(&game, &book)?;
    assert_eq!(second.report()["board"]["held_at"], 45);
    assert_ne!(next, crashed);
    practice(second, &Tour::read("lanterns,weir", None)?, 0, &next)?;
    let (fresh, out) = journeys::next(&game, &book)?;
    let baseline = Road::new(super::super::Progress::new(&book));
    assert_eq!(fresh.report(), baseline.report());
    assert!(!out.exists());
    assert_eq!(fs::read(path.join("active.json"))?, before);
    let other = outline::compose(outline::SAMPLE)?;
    assert_ne!(journeys::next(&game, &other)?.1.parent(), out.parent());
    fs::write(next.join("resume.json"), b"{}")?;
    assert!(journeys::next(&game, &book).is_err());
    Ok(())
}

#[test]
fn automatic_slots_never_wrap_around_and_reuse_a_number() -> Result<()> {
    let root = Temp::new("occupied")?;
    let book = outline::compose(outline::SAMPLE)?;
    let file = root.0.join("Saltwind.TVG");
    assert!(is_game(&file));
    let (_, first) = journeys::next(&file, &book)?;
    let parent = first.parent().unwrap();
    let last = parent.join("Trip-9999");
    fs::create_dir(&last)?;
    assert!(journeys::next(&file, &book).is_err());
    assert!(!first.exists());
    assert!(last.is_dir());
    Ok(())
}

#[cfg(unix)]
#[test]
fn refuse_links_at_the_save_root_slot_and_close_marker() -> Result<()> {
    use std::os::unix::fs::symlink;
    let root = Temp::new("links")?;
    let book = outline::compose(outline::SAMPLE)?;
    let file = root.0.join("Game.tvg");
    let target = root.0.join("Elsewhere");
    fs::create_dir(&target)?;
    let parent = root.0.join(format!("Trips-{}", book.id()));
    symlink(&target, &parent)?;
    assert!(journeys::next(&file, &book).is_err());
    fs::remove_file(&parent)?;
    let (_, first) = journeys::next(&file, &book)?;
    symlink(&target, &first)?;
    assert!(journeys::next(&file, &book).is_err());
    fs::remove_file(&first)?;
    fs::create_dir(&first)?;
    symlink(target.join("absent"), first.join("resume.json"))?;
    assert!(journeys::next(&file, &book).is_err());
    assert_eq!(fs::read_dir(&target)?.count(), 0);
    Ok(())
}

#[test]
fn changing_a_sweep_moves_the_picture_without_a_camera_edit() -> Result<()> {
    let root = Temp::new("retime")?;
    let scene = root.put(
        "bell-scene.json",
        include_bytes!("../../../examples/last-bell.json"),
    )?;
    let mut plan: Value = serde_json::from_slice(outline::LAST_BELL)?;
    let mut hits = vec![];
    let mut products = vec![];
    for ticks in [21, 33] {
        plan["encounters"][0]["moves"][2]["windup"] = json!(ticks);
        let input = root.put(&format!("story-{ticks}.json"), &serde_json::to_vec(&plan)?)?;
        let path = root.path(&format!("story-{ticks}.tvg"));
        let result = run(&["road", "build", &input, &path, "--scene", &scene])?;
        assert_eq!(result["ok"], true, "{}", result["paths"]);
        let row = &result["trials"][1]["attacks"][2];
        assert_eq!(row["id"], "backhand");
        let id = result["game"]["file_blake3_256"].as_str().unwrap();
        let view = run(&["--game", &path, id, "--route", "rope,tide", "plan"])?;
        let shot = view["shots"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "backhand")
            .unwrap();
        assert_eq!(shot["status"], "ready");
        assert_eq!(shot["boundary"], row["first_hit"]);
        hits.push(shot["boundary"].as_u64().unwrap());
        products.push(id.to_owned());
    }
    assert_ne!(products[0], products[1]);
    assert_ne!(hits[0], hits[1]);
    Ok(())
}
