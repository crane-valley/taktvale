use anyhow::{Error, Result};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};
use taktvale_action::frontier::{Journal, Mission, SAMPLE, Save, compose};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Lab(PathBuf);

fn read(path: impl AsRef<Path>) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn edit(path: impl AsRef<Path>, change: impl FnOnce(&mut Value)) -> Result<()> {
    let path = path.as_ref();
    let mut v = read(path)?;
    change(&mut v);
    fs::write(path, v.to_string())?;
    Ok(())
}

impl Lab {
    fn new() -> Result<Self> {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("strike-{}-{id}", std::process::id()));
        fs::create_dir(&root)?;
        Ok(Self(root))
    }
    fn run(&self, args: &[&str], ok: bool) -> Result<Value> {
        let p = Command::new(env!("CARGO_BIN_EXE_taktvale-strike"))
            .current_dir(&self.0)
            .args(args)
            .output()?;
        let v: Value = serde_json::from_slice(&p.stdout)?;
        assert_eq!(p.status.success(), ok, "{args:?} {v}");
        assert_eq!(v["ok"], ok);
        Ok(v)
    }
    fn short(weapon: &str) -> Result<Self> {
        let l = Self::new()?;
        let mission = Mission::read(SAMPLE.as_bytes()).map_err(Error::msg)?;
        let game = Journal::new(mission).map_err(Error::msg)?;
        fs::write(l.0.join("entry.json"), serde_json::to_vec(&game.save())?)?;
        l.run(&["init", weapon, "work", "entry.json"], true)?;
        Ok(l)
    }
    fn bake(&self, dir: &str) -> Result<Value> {
        let v = self.run(&["bake", "work", dir], true)?;
        assert_eq!(v, read(self.0.join(dir).join("report.json"))?);
        let page = fs::read_to_string(self.0.join(dir).join("index.html"))?;
        assert!(!page.contains('\r'));
        let (_, tail) = page
            .split_once(r#"<script id="data" type="application/json">"#)
            .unwrap();
        let (raw, _) = tail.split_once("</script>").unwrap();
        assert_eq!(serde_json::from_str::<Value>(raw)?, v);
        assert!(!raw.contains('<'));
        Ok(v)
    }
    fn reject(&self, dir: &str) -> Result<Value> {
        let v = self.run(&["bake", "work", dir], false)?;
        let path = self.0.join(dir);
        for f in ["report.json", "after.json", "guide.json"] {
            assert!(!path.join(f).exists(), "{dir}/{f}");
        }
        Ok(v)
    }
    fn track(&self) -> PathBuf {
        self.0.join("work/strike.json")
    }
    fn motion(&self) -> PathBuf {
        self.0.join("work/source/motion.json")
    }
    fn settings(&self) -> PathBuf {
        self.0.join("work/source/settings.json")
    }
    fn save(&self, path: &str) -> Result<Save> {
        let s = Save::read(&fs::read(self.0.join(path))?).map_err(Error::msg)?;
        s.verify().map_err(Error::msg)?;
        Ok(s)
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn bake_change_a_real_hit_and_undo_on_the_same_four_lanes() -> Result<()> {
    let l = Lab::new()?;
    l.run(&["init", "heavy", "work"], true)?;
    let baseline = l.bake("baseline")?;
    let original = l.save("work/original.json")?;
    assert_eq!(baseline["changed_samples"], json!([]));
    assert_eq!(baseline["track"]["windows"], json!([9, 6]));
    assert_eq!(original, l.save("baseline/after.json")?);
    assert_eq!(
        baseline["comparison"]["before"],
        baseline["comparison"]["after"]
    );
    let hit = &baseline["comparison"]["before"]["selected_attack"]["first_hits"][0];
    let sample = hit["sample"].as_u64().expect("recorded heavy strike") as usize;
    let [_, x, y, z] = original.mission.weapons.heavy.path[sample];
    l.run(&["init", "light", "work"], false)?;
    l.run(&["bake", "work", "baseline"], false)?;
    edit(l.track(), |t| {
        t["offsets"] = json!([{"sample":sample,"by":[-16384-x,24576-y,-z]}])
    })?;
    let result = l.bake("edited")?;
    assert_eq!(result["changed_samples"], json!([sample]));
    assert_eq!(result["asset"], baseline["asset"]);
    assert_ne!(result["path"], baseline["path"]);
    let pair = &result["comparison"];
    assert!(pair["changed_check_inputs"].as_u64().unwrap() > 0);
    assert!(pair["changed_hit_inputs"].as_u64().unwrap() > 0);
    let first = pair["first_changed_hits"]["input"].as_u64().unwrap();
    assert!(first <= hit["input"].as_u64().unwrap());
    let before = l.save("edited/before.json")?;
    let after = l.save("edited/after.json")?;
    assert_eq!(before, original);
    let mut copy = after.mission.clone();
    copy.weapons.heavy.path = before.mission.weapons.heavy.path.clone();
    assert_eq!(copy, before.mission);
    assert_ne!(before.source, after.source);
    assert_eq!(
        u64::from(after.tick),
        pair["common_inputs"].as_u64().unwrap()
    );
    for t in 0..after.tick {
        assert_eq!(before.at(t), after.at(t));
    }
    let guide: compose::Brief = serde_json::from_slice(&fs::read(l.0.join("edited/guide.json"))?)?;
    assert!(guide.sheet.cues.is_empty());
    assert_eq!(guide.mission, after.mission);
    edit(l.track(), |t| t["offsets"] = json!([]))?;
    assert_eq!(l.bake("undo")?, baseline);
    assert_eq!(l.save("undo/after.json")?, original);
    Ok(())
}

#[test]
fn aim_uses_the_exported_front_and_resolves_a_parented_marker_in_metres() -> Result<()> {
    let l = Lab::short("light")?;
    let first = l.bake("as_is")?;
    assert_eq!(first["before_path"], first["path"]);
    assert_eq!(first["comparison"]["common_inputs"], 0);
    assert!(first["comparison"]["first_changed_hits"].is_null());
    let folder = l.0.join("new-source");
    fs::create_dir(&folder)?;
    let mut settings = read(l.settings())?;
    settings["space"]["payload"] = json!({"axes":["+x","+y","+z"],"front":"+x",
        "metres_per_unit":[1,100],"seconds_per_unit":[1,120]});
    fs::write(folder.join("settings.json"), settings.to_string())?;
    let mut animation = read(l.motion())?;
    animation["nodes"][1]["markers"] = json!([[25, 0, 0]]);
    // Rotating +X onto -Z puts this marker at +0.25 m to the right
    // of the fighter. Moving the feet must leave the reach unchanged.
    for (i, pose) in animation["poses"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        pose["time"] = json!(2 * i + 1);
        pose["local"][0][3] = json!([i * 100, 200, -300]);
        pose["local"][1] = json!([[0, 0, -1], [0, 1, 0], [1, 0, 0], [200, 125, 50]]);
    }
    fs::write(folder.join("motion.json"), animation.to_string())?;
    let v = l.run(&["bake", "work", "pose", "new-source"], true)?;
    assert_eq!(v["times"], json!([1, 3, 5, 7, 9, 11, 13]));
    assert_eq!(v["changed_samples"], json!([0, 1, 2, 3, 4, 5, 6]));
    for row in v["path"].as_array().unwrap() {
        assert_eq!(row, &json!([1, 1024, 5120, 8192]));
    }
    assert_ne!(first["asset"]["source"], v["asset"]["source"]);
    let m = read(folder.join("motion.json"))?;
    assert_eq!(m, animation);
    assert_eq!(l.bake("back")?, first);
    Ok(())
}

#[test]
fn remove_the_foot_offset_before_rounding_and_apply_edits_afterwards() -> Result<()> {
    let l = Lab::short("light")?;
    edit(l.motion(), |v| {
        let start = &mut v["poses"][0]["local"];
        start[0][3] = json!([0.25 / 4096.0, 0, 0]);
        start[1][3] = json!([-0.5 / 4096.0, 0.5 / 4096.0, -0.5 / 4096.0]);
    })?;
    edit(l.track(), |t| {
        t["offsets"] = json!([{"sample":0,"by":[1,2,3]}])
    })?;
    let result = l.bake("tie")?;
    assert_eq!(result["measured_units"][0], json!([-1, 1, 1]));
    assert_eq!(result["path"][0], json!([1, 0, 3, 4]));
    assert_eq!(result["changed_samples"], json!([0]));
    Ok(())
}

#[test]
fn invalid_clips_do_not_publish_a_report_or_a_playable_recording() -> Result<()> {
    let l = Lab::short("light")?;
    let reference = read(l.track())?;
    for (i, (field, value)) in [
        ("windows", json!([])),
        ("windows", json!([0, 7])),
        ("windows", json!([1, 1, 1, 1, 1, 1, 1, 1, 1])),
        ("windows", json!([65])),
        ("windows", json!([8])),
        ("version", json!(2)),
        ("feet", json!("blade")),
        ("marker", json!(1)),
        ("blade", json!("wrong")),
        ("asset", json!("../swing")),
        ("first_time", json!(u32::MAX)),
        (
            "offsets",
            json!([{"sample":1,"by":[0,0,0]},{"sample":1,"by":[2,1,1]}]),
        ),
        ("offsets", json!([{"sample":7,"by":[0,0,1]}])),
        ("offsets", json!([{"sample":0,"by":[0,i64::MAX,0]}])),
        ("offsets", json!([{"sample":0,"by":[0,0,-6000]}])),
        ("offsets", json!([[0, [1, 2, 3]]])),
    ]
    .into_iter()
    .enumerate()
    {
        let mut t = reference.clone();
        t[field] = value;
        fs::write(l.track(), t.to_string())?;
        l.reject(&format!("bad{i}"))?;
    }
    fs::write(l.track(), reference.to_string())?;
    let config = fs::read_to_string(l.settings())?;
    let duplicate = config.replacen('{', "{\"flip_v\":true,\"flip_v\":false,", 1);
    fs::write(l.settings(), duplicate)?;
    l.reject("duplicate")?;
    fs::write(l.settings(), &config)?;
    edit(l.settings(), |v| {
        v["space"]["payload"]["seconds_per_unit"] = json!([1, 24])
    })?;
    let failed = l.reject("retime")?;
    assert!(failed["error"].as_str().unwrap().contains("60 Hz"));
    fs::write(l.settings(), &config)?;
    edit(l.motion(), |v| v["poses"][0]["local"][0][0][0] = json!(-1))?;
    l.reject("turned")?;
    fs::write(l.motion(), vec![b' '; 1024 * 1024 + 1])?;
    l.reject("huge")?;
    Ok(())
}

#[test]
fn the_source_must_replay_even_when_no_sample_is_used() -> Result<()> {
    let l = Lab::short("light")?;
    edit(l.0.join("work/original.json"), |s| {
        s["state"] = json!("corrupt")
    })?;
    l.run(&["init", "heavy", "copy", "work/original.json"], false)?;
    assert!(!l.0.join("copy").exists());
    let error = l.reject("invalid")?;
    assert!(error["error"].as_str().unwrap().contains("diverged"));
    Ok(())
}

#[test]
fn both_sides_of_the_height_boundary_are_playable_on_the_source_commands() -> Result<()> {
    let l = Lab::new()?;
    let report = l.run(&["edge", "heavy", "edge"], true)?;
    assert_eq!(report, read(l.0.join("edge/edge.json"))?);
    let edge = &report["edge"];
    assert_eq!(edge["inside"]["result"], "hit");
    assert_eq!(edge["outside"]["result"], "miss");
    let inner = edge["inside_by"].as_i64().unwrap();
    let outer = edge["outside_by"].as_i64().unwrap();
    assert_eq!(inner, outer - outer.signum());
    let boundary = edge["boundary"].as_u64().unwrap() as u32;
    for (source, name, expected) in [("edge/inside", "a", "hit"), ("edge/outside", "b", "miss")] {
        let result = l.run(&["bake", source, name], true)?;
        let s = l.save(&format!("{name}/after.json"))?;
        let info = s.explain(boundary, false).map_err(Error::msg)?;
        let target = &edge["original"]["candidate"];
        let check = info
            .contacts
            .iter()
            .find(|c| json!(c.check.candidate) == *target)
            .unwrap();
        let record = json!(check.check);
        assert_eq!(record["result"], expected);
        assert_eq!(record, edge[if name == "a" { "inside" } else { "outside" }]);
        let selected = info
            .contacts
            .iter()
            .find(|c| {
                c.check.candidate.attacker == check.check.candidate.attacker
                    && c.check.result == taktvale_action::hunt::Decision::Hit
            })
            .map(|c| c.check.candidate);
        assert_eq!(
            json!(selected),
            edge[if name == "a" {
                "inside_strike"
            } else {
                "outside_strike"
            }]
        );
        if name == "b" {
            assert_eq!(
                result["comparison"]["first_changed_hits"]["boundary"],
                boundary
            );
        }
    }
    let short = Lab::short("heavy")?;
    short.run(&["edge", "heavy", "none", "entry.json"], false)?;
    assert!(!short.0.join("none").exists());
    Ok(())
}

#[test]
fn changing_windows_and_duration_keeps_the_recorded_rules_and_commands() -> Result<()> {
    let l = Lab::new()?;
    let mut mission = Mission::read(SAMPLE.as_bytes()).map_err(Error::msg)?;
    mission.rules = 1;
    let mut journal = Journal::new(mission).map_err(Error::msg)?;
    for _ in 0..1150 {
        let orders = journal.game().scripted();
        journal.step(orders).map_err(Error::msg)?;
    }
    let source = journal.save();
    fs::write(l.0.join("legacy.json"), serde_json::to_vec(&source)?)?;
    l.run(&["init", "heavy", "work", "legacy.json"], true)?;
    let base = l.bake("original")?;
    assert_eq!(l.save("original/after.json")?, source);
    let stats = &base["comparison"]["before"]["selected_attack"];
    assert!(!stats["first_hits"].as_array().unwrap().is_empty());
    edit(l.track(), |v| v["windows"] = json!([1, 8, 6]))?;
    let split = l.bake("split")?;
    assert_eq!(split["measured_units"], base["measured_units"]);
    assert_eq!(split["path"][1][0], 2);
    assert_eq!(split["path"][9][0], 3);
    assert_eq!(split["changed_samples"], json!((1..15).collect::<Vec<_>>()));
    assert!(split["comparison"]["changed_hit_inputs"].as_u64().unwrap() > 0);
    edit(l.track(), |v| v["windows"] = json!([9]))?;
    let shorter = l.bake("one")?;
    assert_eq!(shorter["changed_samples"], json!([9, 10, 11, 12, 13, 14]));
    assert_eq!(shorter["path"].as_array().unwrap().len(), 9);
    for label in ["split", "one"] {
        assert_eq!(l.save(&format!("{label}/before.json"))?, source);
        let after = l.save(&format!("{label}/after.json"))?;
        assert_eq!(after.mission.rules, 1);
        assert_eq!(after.lanes, source.lanes);
        assert_ne!(after.source, source.source);
    }
    Ok(())
}

#[test]
fn repair_an_observed_miss_and_confirm_the_unmodified_lanes() -> Result<()> {
    let l = Lab::new()?;
    let study = l.run(&["edge", "heavy", "edge"], true)?;
    let edge = &study["edge"];
    let at = edge["boundary"].as_u64().unwrap();
    let boundary = at.to_string();
    let slot = edge["original"]["candidate"]["attacker"].to_string();
    let zone = edge["original"]["candidate"]["zone"].as_str().unwrap();
    l.run(&["bake", "edge/outside", "miss"], true)?;
    l.run(&["bake", "edge/inside", "touch"], true)?;
    let before = fs::read(l.0.join("miss/after.json"))?;
    let fixed = l.run(
        &["aim", &boundary, &slot, zone, "fixed", "miss/after.json"],
        true,
    )?;
    assert_eq!(fixed, read(l.0.join("fixed/aim.json"))?);
    let proposal = &fixed["proposal"];
    assert_eq!(proposal["before"], edge["outside"]);
    assert_eq!(
        proposal["by"],
        -edge["outside_by"].as_i64().unwrap().signum()
    );
    assert_eq!(fixed["confirmed"], edge["inside"]);
    assert_eq!(fixed["first_changed_hits"]["boundary"], at);
    assert_eq!(proposal["sample"], edge["sample"]);
    assert!(proposal["legal_choices"].as_u64().unwrap() > 0);
    assert_eq!(
        l.save("fixed/result/after.json")?,
        l.save("touch/after.json")?
    );
    assert_eq!(fs::read(l.0.join("miss/after.json"))?, before);
    assert_eq!(fs::read(l.0.join("fixed/result/before.json"))?, before);
    l.run(&["bake", "fixed/project", "repeat"], true)?;
    assert_eq!(
        l.save("fixed/result/after.json")?,
        l.save("repeat/after.json")?
    );
    let unchanged = l.run(
        &[
            "aim",
            &boundary,
            &slot,
            zone,
            "unchanged",
            "touch/after.json",
        ],
        true,
    )?;
    assert_eq!(unchanged["proposal"]["by"], 0);
    assert_eq!(unchanged["first_changed_hits"], Value::Null);
    assert_eq!(
        l.save("unchanged/result/after.json")?,
        l.save("touch/after.json")?
    );
    l.run(
        &["aim", &boundary, &slot, zone, "fixed", "miss/after.json"],
        false,
    )?;
    assert_eq!(fixed, read(l.0.join("fixed/aim.json"))?);
    if zone == "crown" {
        let hidden = l.run(
            &[
                "aim",
                &boundary,
                &slot,
                "shell",
                "hidden",
                "touch/after.json",
            ],
            false,
        )?;
        assert!(hidden["error"].as_str().unwrap().contains("priority"));
        assert!(!l.0.join("hidden").exists());
    }
    let consumed = l.run(
        &[
            "aim",
            &(at + 1).to_string(),
            &slot,
            zone,
            "spent",
            "touch/after.json",
        ],
        false,
    )?;
    assert!(
        consumed["error"].as_str().unwrap().contains("already hit"),
        "{consumed}"
    );
    assert!(!l.0.join("spent").exists());
    Ok(())
}

#[test]
fn invalid_or_unrecorded_aims_create_no_study() -> Result<()> {
    let l = Lab::short("light")?;
    for (boundary, slot, zone) in [
        ("0", "0", "crown"),
        ("1", "4", "crown"),
        ("1", "0", "body"),
        ("1", "0", "shell"),
        ("4294967295", "1", "crown"),
    ] {
        l.run(
            &["aim", boundary, slot, zone, "reject", "entry.json"],
            false,
        )?;
        assert!(!l.0.join("reject").exists());
    }
    edit(l.0.join("entry.json"), |s| s["trace"] = json!("bad"))?;
    let bad = l.run(&["aim", "1", "1", "crown", "bad", "entry.json"], false)?;
    assert!(bad["error"].as_str().unwrap().contains("diverged"));
    assert!(!l.0.join("bad").exists());
    Ok(())
}

#[test]
fn reach_cannot_be_repaired_by_a_height_or_by_reusing_a_spent_window() -> Result<()> {
    let l = Lab::new()?;
    let result = l.run(&["aim", "979", "3", "crown", "lateral"], false)?;
    assert!(
        result["error"]
            .as_str()
            .unwrap()
            .contains("Horizontal separation"),
        "{result}"
    );
    assert!(!l.0.join("lateral").exists());
    let current = l.run(&["aim", "979", "3", "shell", "keep"], true)?;
    assert_eq!(current["proposal"]["by"], 0);
    assert!(current["proposal"]["protected_checks"].as_u64().unwrap() >= 3);
    assert_eq!(current["result_trace"], current["source_trace"]);
    let spent = l.run(&["aim", "980", "3", "crown", "spent"], false)?;
    assert!(spent["error"].as_str().unwrap().contains("already hit"));
    Ok(())
}

#[test]
fn placed_edit_rebuilds_the_clocks_and_keeps_the_input_prefix() -> Result<()> {
    use taktvale_action::frontier::world::{WorldJournal, WorldSave};
    let l = Lab::new()?;
    l.run(&["init", "heavy", "local"], true)?;
    let source = l.save("local/original.json")?;
    let first = u64::MAX - u64::from(source.tick);
    let request = json!({"anchor":{"region":[-4,3,8],"local":[262143,0,10]},
        "first_tick":first.to_string(),"expedition":source});
    let original = WorldJournal::place(&serde_json::to_vec(&request)?)
        .map_err(Error::msg)?
        .save()
        .map_err(Error::msg)?;
    fs::write(l.0.join("placed.json"), serde_json::to_vec(&original)?)?;
    let placed = |path: &str| -> Result<WorldSave> {
        let world = WorldSave::read(&fs::read(l.0.join(path))?).map_err(Error::msg)?;
        world.verify().map_err(Error::msg)?;
        assert_eq!(world.summary()["anchor"], request["anchor"]);
        assert_eq!(world.summary()["first_tick"], request["first_tick"]);
        Ok(world)
    };
    let init = l.run(&["init", "heavy", "work", "placed.json"], true)?;
    assert_eq!(init["world"]["before"], original.summary());
    l.bake("control")?;
    assert_eq!(placed("control/after.json")?, original);
    let edge = l.run(&["edge", "heavy", "edge", "placed.json"], true)?;
    let boundary = edge["edge"]["boundary"].as_u64().unwrap();
    assert_eq!(edge["world"]["world_tick"], (first + boundary).to_string());
    for end in ["inside", "outside"] {
        assert_eq!(placed(&format!("edge/{end}/original.json"))?, original);
    }
    let changed = l.run(&["bake", "edge/outside", "outside"], true)?;
    let altered = placed("outside/after.json")?;
    let start = placed("outside/start.json")?;
    assert_eq!(placed("outside/before.json")?, original);
    assert_eq!(start.expedition().mission, altered.expedition().mission);
    assert_eq!(start.expedition().tick, 0);
    assert_eq!(start.summary()["world_tick"], first.to_string());
    assert_eq!(changed["world"]["after"], altered.summary());
    assert_eq!(changed["world"]["world_tick"], edge["world"]["world_tick"]);
    assert_ne!(
        changed["world"]["before"]["spans"],
        altered.summary()["spans"]
    );
    assert_eq!(source.lanes, altered.expedition().lanes);
    let study = l.run(
        &[
            "aim",
            &boundary.to_string(),
            "0",
            "crown",
            "fix",
            "outside/after.json",
        ],
        true,
    )?;
    let fixed = placed("fix/result/after.json")?;
    assert_eq!(study["world"]["world_tick"], edge["world"]["world_tick"]);
    assert_eq!(study["world"]["before"], altered.summary());
    assert_eq!(study["world"]["after"], fixed.summary());
    assert_eq!(fixed.summary()["world_tick"], u64::MAX.to_string());
    assert_eq!(fixed.expedition().lanes, source.lanes);
    assert_eq!(fixed.summary()["spans"], original.summary()["spans"]);
    edit(l.0.join("placed.json"), |v| {
        v["anchor"]["local"][2] = json!(11)
    })?;
    l.run(&["init", "light", "bad", "placed.json"], false)?;
    assert!(!l.0.join("bad").exists());
    fs::copy(l.0.join("placed.json"), l.0.join("work/original.json"))?;
    l.reject("bad-bake")?;
    Ok(())
}
