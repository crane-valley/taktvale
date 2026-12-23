use super::*;
use taktvale_action::camp::{Input, brief::Extension};

const TIDE: &[u8] = include_bytes!("../../../../../../../action/examples/kiln-tide.json");
const LIGHT: &[u8] = include_bytes!("../../../../../examples/kiln-tide.json");
const LODGE: &[u8] = include_bytes!("../../../../../../../action/examples/quay-lodge.json");
const FIRES: &[u8] = include_bytes!("../../../../../../../action/examples/quay-fires.json");

#[test]
fn a_second_voyage_can_supply_the_lodge_without_resetting_the_village() -> Result<()> {
    let trip = Trip::prepare("second tide")?;
    trip.try_play(&["--guide", "ferry,grove"])?;
    let first = Store::open(&trip.path("Home/Village"))?;
    let proposal = first
        .preview_extension(Extension::read(LODGE).unwrap())
        .unwrap();
    let key = proposal.report()["preview_id"].as_str().unwrap().to_owned();
    let village = trip.folder.path("Lodge");
    let source = proposal.publish(&key, Path::new(&village))?;
    let saved = source.transfer()?;
    assert!(
        source
            .preview_extension(Extension::read(FIRES).unwrap())
            .is_err()
    );
    drop(source);

    let route = trip.folder.put("Tide.json", TIDE)?;
    let fires = trip.folder.put("Fires.json", FIRES)?;
    let dest = trip.folder.path("Second port");
    let scene = trip.folder.put("Lanterns.json", LIGHT)?;
    let args = [
        "road", "refit", &village, "10000", &route, "--scene", &scene, "--goal", &fires,
    ];
    let preview = run(&args)?;
    assert_eq!(preview["recommended"], "kiln,scree");
    assert_eq!(preview["published"], false);
    assert_eq!(preview["paths"][0]["goal"]["problem"]["step"], 1);
    assert_eq!(
        preview["paths"][0]["goal"]["problem"]["cause"]["missing"],
        json!([0, 1, 0, 0, 0])
    );
    assert!(!Path::new(&dest).exists());
    let id = preview["preview_id"].as_str().unwrap();
    let built = run(&[&args[..], &["--publish", id, &dest]].concat())?;
    assert_eq!(built["published"], true);
    assert_eq!(built["preview_id"], id);
    assert_eq!(fs::read(Path::new(&dest).join("village.tvc"))?, saved);
    let second = trip.folder.path("Another crossing");
    let ending = run(&[
        "road",
        "passage",
        "--port",
        &dest,
        &second,
        "--guide",
        "kiln,scree",
    ])?;
    let route = &preview["paths"][1];
    assert_eq!(ending["home"]["receipt"], route["arrival"]);
    let back = Store::open(&Path::new(&second).join("Home/Village"))?;
    let more = back
        .preview_extension(Extension::read(FIRES).unwrap())
        .unwrap();
    let goal = &route["goal"];
    assert_eq!(goal["preview_id"], more.report()["preview_id"]);
    assert_eq!(goal["buildings"], more.report()["after"]["buildings"]);
    assert_eq!(goal["inputs"], 26);
    let feast = more.publish(
        goal["preview_id"].as_str().unwrap(),
        &trip.folder.0.join("Feast"),
    )?;
    assert_eq!(feast.tip(), goal["next_tip"].as_str().unwrap());
    assert_eq!(feast.camp().buildings()[0].stock, [6, 1, 6, 0, 0]);
    assert_eq!(feast.camp().buildings().len(), 6);
    assert!(feast.camp().ledger().balanced);
    assert_eq!(Store::open(Path::new(&village))?.transfer()?, saved);
    Ok(())
}

#[test]
fn refits_bind_the_whole_source_and_cannot_publish_over_or_inside_it() -> Result<()> {
    let trip = Trip::prepare("refit stale")?;
    let root = trip.folder.path("Original");
    let mut source: Value = serde_json::from_slice(TIDE)?;
    source["chapters"].as_array_mut().unwrap().truncate(1);
    source["chapters"][0]["next"] = json!([]);
    source["chapters"][0]["health"] = json!(120);
    let raw = serde_json::to_vec(&source)?;
    let route = trip.folder.put("Short.json", &raw)?;
    let goal = trip.folder.put("Fires.json", FIRES)?;
    let args = ["road", "refit", &root, "10000", &route];
    let preview = run(&args)?;
    let id = preview["preview_id"].as_str().unwrap();
    let port = trip.folder.path("Dock");
    let publish = |dir: &str| run(&[&args[..], &["--publish", id, dir]].concat());
    let nested = Path::new(&root).join("Nested");
    assert!(publish(nested.to_str().unwrap()).is_err());
    assert!(!nested.exists());
    assert!(publish(&root).is_err());
    let scene = trip.folder.put("Lanterns.json", LIGHT)?;
    let changed = [&args[..], &["--scene", &scene, "--publish", id, &port]].concat();
    let error = run(&changed).unwrap_err();
    assert!(error.to_string().contains("Stale refit preview"));
    assert!(!Path::new(&port).exists());
    let refusal = run(&[&args[..], &["--goal", &goal]].concat())?;
    assert_eq!(refusal["issue"]["code"], "no_guided_route_meets_goal");
    assert!(refusal.get("preview_id").is_none());
    fs::write(&route, [&raw[..], b"\n"].concat())?;
    assert!(publish(&port).is_err());
    source["depot"]["timber"] = json!(7);
    fs::write(&route, serde_json::to_vec(&source)?)?;
    let short = publish(&port)?;
    assert_eq!(short["issue"]["missing"], json!([3, 0, 0, 0, 0]));
    assert_eq!(short["ok"], false);
    fs::write(&route, &raw)?;
    let mut village = Store::open(Path::new(&root))?;
    assert!(publish(&port).is_err());
    village.step(&village.tip(), Input::Advance(1))?;
    drop(village);
    assert!(publish(&port).is_err());
    assert!(!Path::new(&port).exists());
    let immediate = [&args[..], &["--depart", &port]].concat();
    let started = run(&immediate)?;
    assert_ne!(started["preview_id"], id);
    assert_eq!(started["published"], true);
    assert!(run(&immediate).is_err());
    assert_eq!(
        Store::open(Path::new(&root))?.transfer()?,
        fs::read(Path::new(&port).join("village.tvc"))?
    );
    Ok(())
}
