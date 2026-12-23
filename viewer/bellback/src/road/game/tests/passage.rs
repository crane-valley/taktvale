use super::*;
mod crew;
mod refit;
use taktvale_action::camp::{brief::Brief, store::Store};

struct Trip {
    folder: Temp,
    file: String,
    id: String,
    seed: String,
    save: String,
}
impl Trip {
    fn prepare(label: &str) -> Result<Self> {
        let folder = Temp::new(label)?;
        let plan = Brief::read(include_bytes!(
            "../../../../../../action/examples/copper-quay.json"
        ))
        .unwrap()
        .compose()
        .unwrap()
        .plan;
        let mut store = Store::create(&folder.0.join("Original"), plan.map.clone())?;
        store.run_plan(&plan, plan.inputs.len())?;
        let book = outline::compose(include_bytes!(
            "../../../../../../action/examples/copper-wake.json"
        ))?;
        let product = store
            .provision(&store.tip(), 10000, book)
            .map_err(anyhow::Error::msg)?;
        let data = game::cook(&product, &setting(None)?).map_err(anyhow::Error::msg)?;
        let file = folder.put("Passage.tvg", &data)?;
        let seed = folder.path("Quay.tvc");
        store.export(Path::new(&seed))?;
        let id = identity(&data);
        let save = folder.path("Out and back");
        Ok(Self {
            folder,
            file,
            id,
            seed,
            save,
        })
    }
    fn try_play(&self, args: &[&str]) -> Result<Value> {
        let mut call = vec![
            "road", "passage", &self.file, &self.id, &self.seed, &self.save,
        ];
        call.extend_from_slice(args);
        run(&call)
    }
    fn path(&self, name: &str) -> PathBuf {
        Path::new(&self.save).join(name)
    }
}

#[test]
fn closed_partial_and_finished_trips_survive_without_the_template() -> Result<()> {
    let trip = Trip::prepare("ship journey")?;
    let pause = trip.try_play(&["--guide", "ferry", "--stop", "59"])?;
    assert_eq!(pause["board"]["held_at"], 59);
    assert!(pause["home"].is_null());
    assert!(!trip.path("Home").exists());
    fs::rename(&trip.seed, trip.folder.0.join("Elsewhere.tvc"))?;
    let held = fs::read(trip.path("Trips/Trip-0001/active.json"))?;
    fs::create_dir(trip.path("Trips/Trip-0002"))?;
    assert!(trip.try_play(&["--guide", "cliff"]).is_err());
    let save = Store::open(&trip.path("Quay"))?;
    assert!(trip.try_play(&["--guide", "ferry"]).is_err());
    drop(save);
    let stop = trip.try_play(&["--guide", "ferry"])?;
    assert_eq!(stop["complete"], false);
    assert!(!trip.path("Home").exists());
    let won = trip.try_play(&["--guide", "cliff"])?;
    assert_eq!(won["home"]["published"], true);
    assert_eq!(won["home"]["receipt"]["after"], json!([3, 8, 7, 2, 0]));
    assert_eq!(won["home"]["receipt"]["next_tip"], won["home"]["tip"]);
    assert_eq!(held, fs::read(trip.path("Trips/Trip-0001/active.json"))?);
    let village = trip.path("Home/Village");
    let mut world = Store::open(&village)?;
    assert_eq!(world.tip(), won["home"]["tip"]);
    let tip = world.tip();
    world.step(&tip, taktvale_action::camp::Input::Advance(1))?;
    assert_ne!(world.tip(), tip);
    drop(world);
    let before = Store::open(&village)?.view();
    let recovered = trip.try_play(&[])?;
    assert_eq!(recovered["home"]["published"], false);
    assert_eq!(recovered["home"]["receipt"], won["home"]["receipt"]);
    assert_eq!(before, Store::open(&village)?.view());
    assert_eq!(fs::read_dir(trip.path("Trips"))?.count(), 4);
    assert_eq!(
        Store::open(&trip.folder.0.join("Original"))?.tip(),
        won["home"]["receipt"]["tip"]
    );
    Ok(())
}

#[test]
fn a_closed_victory_recovers_before_publication_and_checks_the_receipt() -> Result<()> {
    let trip = Trip::prepare("disembark")?;
    trip.try_play(&["--guide", "ferry"])?;
    let Adventure { book, .. } = open(Path::new(&trip.file), &trip.id)?;
    let (road, next) = journeys::restore(&trip.path("Trips"), &book)?;
    practice(road, &Tour::read("grove", None)?, 0, &next.unwrap())?;
    let tmp = trip.path(&format!(".voyage-{}-0", std::process::id()));
    fs::create_dir(&tmp)?;
    fs::write(tmp.join("half"), b"unfinished")?;
    let recovered = trip.try_play(&[])?;
    assert_eq!(recovered["home"]["published"], true);
    assert_eq!(
        recovered["home"]["receipt"]["after"],
        json!([9, 2, 6, 2, 0])
    );
    assert_eq!(fs::read(tmp.join("half"))?, b"unfinished");
    let before = Store::open(&trip.path("Home/Village"))?.tip();
    fs::write(trip.path("Home/cargo.json"), b"{}")?;
    assert!(trip.try_play(&[]).is_err());
    assert_eq!(Store::open(&trip.path("Home/Village"))?.tip(), before);
    Ok(())
}

#[test]
fn rejects_unbound_books_changed_saves_and_invalid_arguments() -> Result<()> {
    let trip = Trip::prepare("wrong vessel")?;
    let raw =
        game::cook(&outline::compose(outline::REEDGLASS)?, VIEW).map_err(anyhow::Error::msg)?;
    let other = trip.folder.put("Wrong.tvg", &raw)?;
    assert!(
        run(&[
            "road",
            "passage",
            &other,
            &identity(&raw),
            &trip.seed,
            &trip.save,
            "--guide",
            "lanterns"
        ])
        .is_err()
    );
    for args in [
        &["--guide", "ferry", "--stop"][..],
        &["--from", "other"],
        &["--guide", ""],
    ] {
        assert!(trip.try_play(args).is_err());
    }
    assert!(!Path::new(&trip.save).exists());
    trip.try_play(&["--guide", "ferry", "--stop", "12"])?;
    fs::create_dir(trip.path("Home"))?;
    assert!(trip.try_play(&["--guide", "ferry"]).is_err());
    assert_eq!(fs::read_dir(trip.path("Trips"))?.count(), 1);
    fs::write(trip.path("campaign.id"), b"")?;
    assert!(trip.try_play(&[]).is_err());
    Ok(())
}

#[test]
fn outfit_matches_the_separate_cook_and_the_live_store() -> Result<()> {
    let trip = Trip::prepare("sail plans")?;
    let brief = trip.folder.put(
        "Village plan.json",
        include_bytes!("../../../../../../action/examples/copper-quay.json"),
    )?;
    let route = trip.folder.put(
        "route.json",
        include_bytes!("../../../../../../action/examples/copper-wake.json"),
    )?;
    let port = trip.folder.path("Departure");
    let build = ["road", "outfit", &brief, "pier", &route, &port];
    assert!(run(&["road", "outfit", &brief, "unknown", &route, &port]).is_err());
    let report = run(&build)?;
    assert_eq!(report["ok"], true);
    assert_eq!(report["game"]["file_blake3_256"], trip.id);
    assert_eq!(report["settlement"]["storehouse"], 10000);
    assert_eq!(report["paths"][0]["arrival_items"], 19);
    assert_eq!(
        fs::read(Path::new(&port).join("village.tvc"))?,
        fs::read(&trip.seed)?
    );
    assert_eq!(
        fs::read(Path::new(&port).join("game.tvg"))?,
        fs::read(&trip.file)?
    );
    assert!(run(&build).is_err());
    let won = run(&[
        "road",
        "passage",
        "--port",
        &port,
        &trip.save,
        "--guide",
        "ferry,grove",
    ])?;
    assert_eq!(won["home"]["receipt"]["after"], json!([9, 2, 6, 2, 0]));
    assert_eq!(won["campaign"], report["campaign"]);
    assert_eq!(
        run(&["road", "passage", "--port", &port, &trip.save])?["home"]["published"],
        false
    );
    fs::write(Path::new(&port).join("game.id"), "0".repeat(64))?;
    assert!(run(&["road", "passage", "--port", &port, &trip.save]).is_err());

    let mut heavy: Value = serde_json::from_slice(&fs::read(&route)?)?;
    heavy["chapters"][1]["bounty"]["timber"] = json!(96);
    fs::write(&route, serde_json::to_vec(&heavy)?)?;
    let bad = trip.folder.path("Heavy");
    let report = run(&["road", "outfit", &brief, "pier", &route, &bad])?;
    assert_eq!(report["ok"], false);
    assert_eq!(report["paths"][0]["issue"]["code"], "storehouse_full");
    assert!(!Path::new(&bad).join("game.id").exists());
    Ok(())
}
