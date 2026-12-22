//! Keep the world envelope across changes of view and input, including after 2^53.
use super::*;
use std::{fs, path::PathBuf};
use taktvale_action::{
    frontier::{
        crew::{Placement, Recording},
        world::WorldSave,
    },
    space3::{Position, WorldAnchor, WorldTick},
};

const FIRST: u64 = (1u64 << 53) - 5;

fn place(first: u64) -> Placement {
    Placement {
        anchor: WorldAnchor::new(
            Position::from_parts([-2_000_000_000, 0, 2_000_000_000], [262143, 0, 1]).unwrap(),
        ),
        first_tick: WorldTick(first),
    }
}

fn situated(plain: &Take, first: u64, route: bool) -> Result<Take> {
    let journal = plain.local().verify().map_err(anyhow::Error::msg)?;
    Take::from_recording(Recording::capture(journal, Some(place(first)))?, route)
}

#[test]
fn seek_and_clip_keep_exact_ticks_and_the_original_save() -> Result<()> {
    let mut course = road()?;
    let plain = course.take;
    course.take = situated(&plain, FIRST, true)?;
    let identity = course.take.identity();
    assert_eq!(identity["world"]["first_tick"], FIRST.to_string());
    assert_eq!(identity["world"]["world_tick"], (FIRST + 1624).to_string());
    assert!(plain.identity().get("world").is_none());
    let plan = course.plan();
    for shot in plan["shots"].as_array().unwrap() {
        if let Some(t) = shot["boundary"].as_u64() {
            assert_eq!(shot["world_tick"], (FIRST + t).to_string());
        }
    }
    let mut a = Playback::new(&plain)?;
    let mut b = Playback::new(&course.take)?;
    for t in [0, 901, 965, 1421, 4, 1020, 1624] {
        a.seek(&plain, t)?;
        b.seek(&course.take, t)?;
        assert_eq!(a.trip.save(), b.trip.save());
        assert_ne!(a.stamp(), b.stamp());
        let image = course.prepare(&b, course.scene.camera, course.scene.size)?;
        let frame = course.describe(&b, &image);
        assert_eq!(frame["world_tick"], (FIRST + u64::from(t)).to_string());
    }
    let schedule = clip::Plan::compile(
        &course.take,
        &course.scene,
        course.weather,
        include_bytes!("../../examples/strike.json"),
    )?;
    assert_eq!(schedule.report["take"], identity);
    for frame in schedule.report["frames"].as_array().unwrap() {
        let t = frame["boundary"].as_u64().unwrap();
        assert_eq!(frame["world_tick"], (FIRST + t).to_string());
    }
    let data = &schedule.inputs[0].1;
    assert_eq!(Recording::read(data)?, course.take.recording);
    Ok(())
}

#[test]
fn overflow_stops_input_before_the_view_or_branch_can_consume_it() -> Result<()> {
    let plain = Take::expedition(&Source::Sample)?;
    let mut prefix = Playback::new(&plain)?;
    prefix.seek(&plain, 901)?;
    let at_limit = Take::from_recording(
        Recording::capture(prefix.trip, Some(place(u64::MAX - 901)))?,
        true,
    )?;
    let mut play = Playback::new(&at_limit)?;
    play.seek(&at_limit, 901)?;
    let before = play.trip.save();
    let order = play.trip.game().scripted();
    assert_eq!(
        play.advance(order).unwrap_err().to_string(),
        "world_tick_overflow"
    );
    assert_eq!(play.trip.save(), before);
    assert!(at_limit.capture(plain.local().clone()).is_err());
    Ok(())
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn interrupted_automatic_return_writes_the_last_valid_checkpoint() -> Result<()> {
    let plain = Take::expedition(&Source::Sample)?;
    let mut player = Playback::new(&plain)?;
    player.seek(&plain, 901)?;
    let first = u64::MAX - 1450;
    let entry = Take::from_recording(Recording::capture(player.trip, Some(place(first)))?, false)?;
    let mut play = Playback::new(&entry)?;
    play.seek(&entry, 901)?;
    let mut control = branch::Control::begin(&play, 0, false)?;
    while control.active(&play) {
        play.advance(
            plain
                .local()
                .at(play.boundary())
                .map_err(anyhow::Error::msg)?,
        )?;
    }
    assert_eq!(play.boundary(), 1358);
    let path = std::env::temp_dir().join(format!("taktvale-world-return-{}", std::process::id()));
    fs::create_dir(&path)?;
    let dir = Scratch(path);
    let output = dir.0.join("stopped.json");
    let error = control
        .save_live(&entry, &mut play, &mut fs::File::create_new(&output)?)
        .unwrap_err();
    assert_eq!(error.to_string(), "world_tick_overflow");
    assert_eq!(play.boundary(), 1450);
    let saved = WorldSave::read(&fs::read(&output)?).map_err(anyhow::Error::msg)?;
    let restored = saved.verify().map_err(anyhow::Error::msg)?;
    assert_eq!(restored.world_tick().0, u64::MAX);
    assert_eq!(restored.anchor(), place(first).anchor);
    assert_eq!(saved.expedition(), &play.trip.save());
    Ok(())
}

#[test]
fn cli_keeps_the_world_when_playing_from_entry_and_escaping_damage() -> Result<()> {
    let source = situated(&Take::load(&Source::Sample)?, FIRST, false)?;
    let path = std::env::temp_dir().join(format!("taktvale-world-take-{}", std::process::id()));
    fs::create_dir(&path)?;
    let root = Scratch(path);
    let json = root.0.join("original.json");
    let original = serde_json::to_vec(&source.recording)?;
    fs::write(&json, &original)?;
    let entry = root.0.join("entry.json");
    let study = root.0.join("dodge");
    let cli = |tail: &[&str]| {
        let mut args = vec!["--save".to_string(), json.to_str().unwrap().to_string()];
        args.extend(tail.iter().map(|v| v.to_string()));
        run(&args)
    };
    let record = cli(&["entry", entry.to_str().unwrap()])?;
    let bytes = fs::read(&entry)?;
    let entered = WorldSave::read(&bytes).map_err(anyhow::Error::msg)?;
    assert_eq!(record["entry"], 901);
    assert_eq!(record["world"], entered.summary());
    assert_eq!(record["save_sha256"], digest(&bytes));
    assert_eq!(entered.verify().unwrap().world_tick().0, FIRST + 901);
    let hit = cli(&["explain", "1020"])?;
    assert_eq!(hit["world_tick"], (FIRST + 1020).to_string());
    let result = cli(&["evade", "1020", "3", study.to_str().unwrap()])?;
    assert_eq!(result["world"], source.identity()["world"]);
    assert_eq!(fs::read(study.join("original.json"))?, original);
    let branch = fs::read(study.join("branch.json"))?;
    let modified = WorldSave::read(&branch).map_err(anyhow::Error::msg)?;
    assert_eq!(serde_json::to_value(&modified)?, result["save"]);
    assert_eq!(modified.verify().unwrap().world_tick().0, FIRST + 1045);
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(study.join("report.json"))?)?,
        result
    );
    assert_eq!(fs::read(&json)?, original);
    let mut bad: Value = serde_json::from_slice(&original)?;
    bad["anchor"]["local"][0] = json!(0);
    let rejected = root.0.join("bad.json");
    fs::write(&json, serde_json::to_vec(&bad)?)?;
    assert!(cli(&["entry", rejected.to_str().unwrap()]).is_err());
    assert!(!rejected.exists());
    Ok(())
}
