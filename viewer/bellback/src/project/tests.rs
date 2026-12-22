use super::*;
use std::{fs, path::PathBuf};
use taktvale_action::frontier::{Journal, crew::Recording};

fn edit(files: &mut Files, name: &'static str, f: impl FnOnce(&mut Value)) {
    let mut input = serde_json::from_slice(&files[name]).unwrap();
    f(&mut input);
    files.insert(name, serde_json::to_vec(&input).unwrap());
}

fn invoke(args: &[&str]) -> Result<Value> {
    run(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn compile_reopen_and_replay_the_same_expedition() -> Result<()> {
    let temp = std::env::temp_dir().join(format!("field notes {}", std::process::id()));
    fs::create_dir(&temp)?;
    let root = Scratch(temp);
    let src = root.0.join("source");
    let dir = root.0.join("output");
    let a = src.to_str().unwrap();
    let b = dir.to_str().unwrap();
    let fresh = invoke(&["new", a])?;
    assert!(invoke(&["new", a]).is_err());
    let checked = invoke(&["check", a])?;
    let built = invoke(&["build", a, b])?;
    assert_eq!(fresh["inputs"], built["inputs"]);
    assert_eq!(checked["take"], built["take"]);
    assert_eq!(built["ok"], true);
    assert_eq!(built["take"]["expedition_end"], 1663);
    assert_eq!(built["take"]["world"]["world_tick"], "9007199254742653");
    assert_eq!(built["shots"].as_array().unwrap().len(), 10);
    assert_eq!(built["take"]["boundaries"]["contact"], 917);
    assert_eq!(built["take"]["boundaries"]["route"]["delivery"]["slot"], 3);
    assert_eq!(built, invoke(&["verify", b])?);
    let read = |name| Recording::read(&fs::read(dir.join(name))?);
    let start = read("start.json")?;
    let finished = read("save.json")?;
    assert_eq!(start.local().tick, 0);
    assert_eq!(start.local().source, finished.local().source);
    let mut journal = start.local().verify().unwrap();
    while !journal.game().finished() {
        journal.step(journal.game().scripted()).unwrap();
    }
    assert_eq!(&journal.save(), finished.local());
    assert_eq!(open(&dir)?.0.recording, finished);
    let cmd = ["--project", b, "plan"].map(String::from);
    let plan = crate::run(&cmd)?;
    assert_eq!(plan["shots"], built["shots"]);
    assert_eq!(plan["take"], built["take"]);
    for args in [
        vec!["--project", b, "--save", a, "plan"],
        vec!["--wind", "calm", "--project", b, "plan"],
        vec!["--project", b, "--scene", a, "plan"],
        vec!["--project", b, "clip-check", b],
    ] {
        assert!(crate::run(&args.into_iter().map(String::from).collect::<Vec<_>>()).is_err());
    }
    assert!(invoke(&["build", a, b]).is_err());
    let page = fs::read(dir.join("index.html"))?;
    fs::write(dir.join("index.html"), &page[..page.len() - 1])?;
    assert!(invoke(&["verify", b]).is_err());
    fs::write(dir.join("index.html"), page)?;
    fs::write(dir.join("report.json"), "{}")?;
    assert!(invoke(&["verify", b]).is_err());
    fs::write(src.join("wind.json"), vec![b' '; 4097])?;
    assert!(invoke(&["check", a]).is_err());
    Ok(())
}

#[test]
fn failed_goals_produce_a_replay_and_safe_report() -> Result<()> {
    let mut files = source::example();
    let title = "</script><b>Falls & stream</b>";
    edit(&mut files, "project.json", |v| {
        v["title"] = json!(title);
        v["goals"]["finish_by"] = json!(1662);
        v["goals"]["min_hero_hp"] = json!(100);
    });
    edit(&mut files, "scene.json", |v| {
        v["shots"][1]["shift"] = json!(-3600)
    });
    let project = source::compile(&files)?;
    let mut summary = report(&project, &files);
    assert_eq!(summary["ok"], false);
    let issues = summary["issues"].as_array().unwrap();
    assert!(issues.iter().any(|v| v["code"] == "late" && v["by"] == 1));
    assert!(issues.iter().any(|v| v["code"] == "low_hp"));
    assert!(
        issues
            .iter()
            .any(|v| v["code"] == "missed_shot" && v["id"] == "harvest")
    );
    let out = export(&project, atlas::tracks(project.take.local())?, &mut summary)?;
    let html = std::str::from_utf8(&out["index.html"])?;
    assert!(!html.contains(title));
    let data = html
        .split_once("id=\"data\" type=\"application/json\">")
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    let data: Value = serde_json::from_str(data)?;
    assert_eq!(data["report"]["title"], title);
    assert_eq!(data["report"]["ok"], false);
    assert_eq!(Recording::read(&out["save.json"])?, project.take.recording);
    check_map(&data, &project)?;
    Ok(())
}

fn check_map(data: &Value, project: &Expedition) -> Result<()> {
    let save = project.take.local();
    let mut play = Journal::new(save.mission.clone()).unwrap();
    type Keys = Vec<(u32, [i32; 2])>;
    let paths: [Keys; 4] = serde_json::from_value(data["positions"].clone())?;
    for t in 0..=save.tick {
        for (path, seat) in paths.iter().zip(play.game().state().team) {
            let i = path.partition_point(|p| p.0 < t);
            let (end, pos) = path[i];
            if t == end {
                assert_eq!(pos, seat.at);
            } else {
                let (start, from) = path[i - 1];
                for axis in 0..2 {
                    let distance = i64::from(pos[axis]) - i64::from(from[axis]);
                    let offset = i64::from(seat.at[axis]) - i64::from(from[axis]);
                    assert_eq!(
                        distance * i64::from(t - start),
                        offset * i64::from(end - start)
                    );
                }
            }
        }
        if t < save.tick {
            play.step(save.at(t).unwrap()).unwrap();
        }
    }
    Ok(())
}

#[test]
fn malformed_inputs_are_rejected_and_cue_conflicts_keep_their_indices() {
    for (name, field, invalid) in [
        ("project.json", "first_tick", json!("090")),
        ("project.json", "first_tick", json!(9007199254740993_u64)),
        ("project.json", "first_tick", json!(u64::MAX.to_string())),
        (
            "project.json",
            "anchor",
            json!({"region":[0,0,0], "local":[0,0,262144]}),
        ),
        (
            "project.json",
            "goals",
            json!({"finish_by":100,"min_hero_hp":0,"shots":["unknown"]}),
        ),
        ("mission.json", "routes", json!([["missing"], [], [], []])),
        ("wind.json", "gust_mps", json!(55)),
        ("scene.json", "expedition", json!(false)),
        ("cues.json", "version", json!(4)),
    ] {
        let mut files = source::example();
        edit(&mut files, name, |v| v[field] = invalid);
        assert!(source::compile(&files).is_err(), "{field}");
    }
    let mut files = source::example();
    edit(&mut files, "cues.json", |v| {
        let duplicate = v["cues"][0].clone();
        v["cues"].as_array_mut().unwrap().push(duplicate);
    });
    let issue = source::compile(&files)
        .err()
        .unwrap()
        .downcast::<Problem>()
        .unwrap()
        .0;
    assert_eq!(issue["cue"], 4);
    assert_eq!(issue["conflicting_cue"], 0);
    assert_eq!(issue["pointer"], "/cues/4");
    let mut files = source::example();
    edit(&mut files, "mission.json", |v| {
        v["routes"][2][1] = json!("by-the-shore")
    });
    let invalid = source::compile(&files)
        .err()
        .unwrap()
        .downcast::<Problem>()
        .unwrap()
        .0;
    assert_eq!(invalid["file"], "mission.json");
    assert_eq!(invalid["pointer"], "/routes/2/1");
    assert!(
        invalid["available"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "ferry")
    );
}

#[test]
fn promote_only_a_verified_path_and_retime_the_guide() -> Result<()> {
    let temp = std::env::temp_dir().join(format!("blade transfer {}", std::process::id()));
    fs::create_dir(&temp)?;
    let root = Scratch(temp);
    let src = root.0.join("camp");
    let result = root.0.join("blade");
    let out = root.0.join("edited");
    let fresh = out.to_str().unwrap();
    let apply = || {
        invoke(&[
            "weapon",
            src.to_str().unwrap(),
            result.to_str().unwrap(),
            fresh,
        ])
    };
    let inputs = source::example();
    source::publish(&src, &inputs)?;
    fs::create_dir(&result)?;
    let original = source::compile(&inputs)?.take;
    let save = original.local();
    let mut changed = save.mission.clone();
    changed.weapons.heavy.path[1][2] = 3388;
    let mut fixed = Journal::new(changed).unwrap();
    let write = |name: &str, tape: &Recording| {
        fs::write(result.join(name), serde_json::to_vec(tape).unwrap())
    };
    write("before.json", &original.recording)?;
    write(
        "after.json",
        &Recording::capture(fixed.save().verify().unwrap(), original.placement)?,
    )?;
    assert!(apply().unwrap_err().to_string().contains("shared end"));
    for input in 0..save.tick {
        fixed.step(save.at(input).unwrap()).unwrap();
    }
    assert_eq!(fixed.game().state().stage, Stage::Encounter);
    let mut moved = original.placement.unwrap();
    moved.first_tick.0 += 1;
    write(
        "after.json",
        &Recording::capture(fixed.save().verify().unwrap(), Some(moved))?,
    )?;
    assert!(apply().unwrap_err().to_string().contains("placement"));
    assert!(!out.exists());
    let changed = Recording::capture(fixed, original.placement)?;
    write("after.json", &changed)?;
    let mut actual = apply()?;
    assert_eq!(actual["ok"], true);
    assert_eq!(actual["weapon"]["pointer"], "/weapons/heavy/path");
    assert_eq!(actual["weapon"]["fixed_inputs"]["boundary"], 1663);
    assert_eq!(
        actual["weapon"]["fixed_inputs"]["trace"],
        changed.local().trace
    );
    assert_eq!(actual["take"]["expedition_end"], 1701);
    assert_eq!(actual["take"]["world"]["world_tick"], "9007199254742691");
    actual.as_object_mut().unwrap().remove("weapon");
    assert_eq!(actual, invoke(&["verify", fresh])?);
    let expected = std::str::from_utf8(&inputs["mission.json"])?
        .replace("-2900, 6900, 8540", "-2900, 3388, 8540");
    assert_eq!(fs::read_to_string(out.join("mission.json"))?, expected);
    assert_eq!(source::load(&src)?, inputs);
    for name in ["cues.json", "project.json", "scene.json", "wind.json"] {
        assert_eq!(fs::read(out.join(name))?, inputs[name]);
    }
    let stale = root.0.join("stale");
    assert!(
        invoke(&[
            "weapon",
            fresh,
            result.to_str().unwrap(),
            stale.to_str().unwrap()
        ])
        .unwrap_err()
        .to_string()
        .contains("does not start")
    );
    assert!(!stale.exists());
    Ok(())
}
