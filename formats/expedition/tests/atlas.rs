use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    process::{self, Command},
};
use taktvale_action::frontier::campaign::{Progress, outline};
use taktvale_expedition::{book, identity};

struct Atlas {
    dir: PathBuf,
    id: String,
}

impl Atlas {
    fn new(name: &str, change: impl FnOnce(&mut Value)) -> Self {
        let mut source: Value = serde_json::from_slice(outline::SAMPLE).unwrap();
        change(&mut source);
        let definition = outline::compose(&serde_json::to_vec(&source).unwrap()).unwrap();
        let bytes = book::cook(&definition).unwrap();
        let dir = std::env::temp_dir().join(format!("tv-atlas-{name}-{}", process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("watch.tvb"), &bytes).unwrap();
        Self {
            dir,
            id: identity(&bytes),
        }
    }

    fn run(&self, operation: &str, id: &str, route: &str, name: &str, expected: i32) -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_taktvale-expedition"))
            .current_dir(&self.dir)
            .args(["book", operation, "watch.tvb", id, route, name])
            .output()
            .unwrap();
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{operation} {route} {value}"
        );
        value
    }

    fn read(&self, name: &str) -> (String, Value) {
        let html = fs::read_to_string(self.dir.join(name)).unwrap();
        let payload = html
            .split_once(r#"<script type="application/json" id="journey">"#)
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0;
        let data = serde_json::from_str(payload).unwrap();
        (html, data)
    }
}
impl Drop for Atlas {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).unwrap();
    }
}

#[test]
fn each_logged_mark_has_a_replayed_frame_and_the_same_verified_receipt() {
    let title = "Hearth </script> <b>Fog</b> & Tide";
    let atlas = Atlas::new("full", |plan| {
        plan["title"] = title.into();
        plan["first_tick"] = "9007199254741009".into();
    });
    let id = &atlas.id;
    let route = "sound,crags,narrows";
    let summary = atlas.run("atlas", id, route, "visit.html", 0);
    let (html, data) = atlas.read("visit.html");
    assert!(!html.contains(title));
    assert!(!html.contains('\r'));
    assert_eq!(summary["bytes"], html.len());
    assert_eq!(summary["html_blake3_256"], identity(html.as_bytes()));
    assert_eq!(data["file_blake3_256"], *id);
    assert_eq!(data["outcome"]["title"], title);
    assert_eq!(data["visits"][0]["world"]["first_tick"], "9007199254741009");
    let bytes = fs::read(atlas.dir.join("watch.tvb")).unwrap();
    let loaded = book::open(&bytes, id).unwrap();
    let replay = Progress::new(&loaded.book).rehearse(route).unwrap();
    assert_eq!(replay.report, data["outcome"]);
    assert_eq!(summary["head"], replay.report["head"]);
    assert_eq!(replay.legs.len(), 3);
    for (i, leg) in replay.legs.iter().enumerate() {
        let visit = &data["visits"][i];
        let frames = visit["frames"].as_array().unwrap();
        let marks = visit["marks"].as_array().unwrap();
        let grid = &visit["map"];
        let area = grid["rows"].as_u64().unwrap() * grid["cols"].as_u64().unwrap();
        assert_eq!(grid["cm"].as_array().unwrap().len() as u64, area);
        assert!(area <= 193 * 193);
        assert_eq!(visit["world"], leg.save.summary());
        assert_eq!(visit["trace"], leg.save.expedition().trace);
        assert_eq!(visit["state"], leg.save.expedition().state);
        assert_eq!(visit["chapter"]["id"], leg.chapter);
        assert_eq!(frames[0]["t"], 0);
        assert_eq!(frames.last().unwrap()["t"], leg.save.expedition().tick);
        assert!(
            frames
                .windows(2)
                .all(|pair| pair[0]["t"].as_u64() < pair[1]["t"].as_u64())
        );
        assert!(
            frames
                .iter()
                .all(|f| f["party"].as_array().unwrap().len() == 4)
        );
        assert_eq!(summary["visits"][i]["frames"], frames.len());
        assert_eq!(summary["visits"][i]["events"], marks.len());
        let prefix = route.split(',').take(i + 1).collect::<Vec<_>>().join(",");
        assert_eq!(visit["route"], prefix);
        for moment in summary["visits"][i]["moments"].as_array().unwrap() {
            let pos = moment["frame"].as_u64().unwrap() as usize;
            assert_eq!(moment["boundary"], frames[pos]["t"]);
        }
        for mark in marks {
            let frame = &frames[mark["frame"].as_u64().unwrap() as usize];
            match mark["kind"].as_str().unwrap() {
                "departure" => assert_eq!(frame["t"], 0),
                "strike" | "wound" => assert!(frame["boss"].is_object()),
                "shift" => assert_eq!(frame["boss"]["phase"], 1),
                "delivery" => assert_eq!(frame["camp"]["delivered"], true),
                _ => {}
            }
        }
    }
    let last = &data["visits"][2]["marks"];
    assert!(
        last.as_array()
            .unwrap()
            .iter()
            .any(|m| m["kind"] == "shift")
    );
    assert_eq!(
        atlas.run("atlas-check", id, route, "visit.html", 0)["matches"],
        true
    );
    assert_eq!(
        atlas.run("atlas", id, route, "visit.html", 2)["error"],
        "output_exists"
    );
    assert_eq!(
        fs::read_to_string(atlas.dir.join("visit.html")).unwrap(),
        html
    );
    fs::write(
        atlas.dir.join("edit.html"),
        html.replace("Taktvale", "Edited"),
    )
    .unwrap();
    assert_eq!(
        atlas.run("atlas-check", id, route, "edit.html", 3)["matches"],
        false
    );
}

#[test]
fn prefixes_and_failed_runs_have_distinct_status_and_untrusted_requests_do_not_publish() {
    let atlas = Atlas::new("loss", |plan| {
        plan["chapters"][4]["pack"]["timber"] = json!(0)
    });
    let id = &atlas.id;
    let route = "sound,crags,narrows";
    let prefix = atlas.run("atlas", id, "sound", "start.html", 0);
    assert_eq!(prefix["ok"], true);
    assert_eq!(prefix["complete"], false);
    let fail = atlas.run("atlas", id, route, "lost.html", 3);
    assert_eq!(fail["ok"], false);
    assert_eq!(fail["complete"], false);
    let (_, data) = atlas.read("lost.html");
    assert_eq!(data["outcome"]["deliveries"].as_array().unwrap().len(), 2);
    let last = &data["visits"][2];
    assert_eq!(last["chapter"]["id"], "narrows");
    assert!(
        last["marks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["kind"] == "frozen" || m["kind"] == "budget")
    );
    let checked = atlas.run("atlas-check", id, route, "lost.html", 0);
    assert_eq!(checked["matches"], true);
    assert_eq!(checked["ok"], false);
    assert_eq!(
        atlas.run("atlas-check", id, "sound", "lost.html", 3)["matches"],
        false
    );
    atlas.run("atlas", id, "sound,narrows", "absent.html", 2);
    atlas.run("atlas", &"0".repeat(64), "sound", "absent.html", 2);
    assert!(!atlas.dir.join("absent.html").exists());
    fs::File::create(atlas.dir.join("over.html"))
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    assert_eq!(
        atlas.run("atlas-check", id, "sound", "over.html", 2)["error"],
        "input_limit"
    );
}
