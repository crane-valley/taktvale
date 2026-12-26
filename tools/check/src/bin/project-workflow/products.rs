//! Compare the actual common and display products with the editable inputs.
use super::*;

impl Case<'_> {
    pub fn products(&self, end: &Value, stats: &mut Value) -> Result<Value> {
        let source = &self.inputs["source"];
        let view = &self.inputs["view"];
        save(&self.dir.join("source.json"), source)?;
        save(&self.dir.join("view.json"), view)?;
        let (common, display, camera) = match self.game {
            Emberford => {
                save(&self.dir.join("common.json"), source)?;
                self.expedition(end, stats)?
            }
            Alder => self.settlement(end, stats)?,
        };
        check_camera(self.game, view, &camera)?;
        stats["range"] = self.range(&common, end)?;
        Ok(json!({"common":common,"display":display,"camera":camera}))
    }

    fn range(&self, common: &Value, end: &Value) -> Result<Value> {
        let run = |args: &[&str]| {
            call(
                self.tools
                    .cmd("taktvale-expedition")
                    .current_dir(&self.dir)
                    .arg("ranges")
                    .args(args),
                None,
                0,
            )
        };
        let (cooked, at) = match self.game {
            Emberford => (common.clone(), 1231u64),
            Alder => {
                let cook = run(&["cook-plan", "common.json", "plan.tvplan"])?;
                let plan = product(&self.dir, "plan.tvplan")?;
                let id = digest(&plan["blake3"])?;
                let replay = run(&["run-plan", "plan.tvplan", id])?;
                ensure!(
                    cook["file_blake3_256"] == id
                        && cook["bytes"] == plan["bytes"]
                        && replay["operations"] == end["position"]["boundary"]
                        && replay["map"] == end["content"]
                        && replay["state"] == end["state"]
                        && replay["trace"] == end["trace"],
                    "Cooked settlement replay changed"
                );
                (plan, 70)
            }
        };
        let name = string(&cooked["file"])?;
        let id = digest(&cooked["blake3"])?;
        let receipt = run(&["index", name, id, "inputs.tvspan"])?;
        let index = product(&self.dir, "inputs.tvspan")?;
        let pin = digest(&index["blake3"])?;
        ensure!(
            receipt["product_blake3_256"] == id
                && receipt["product_bytes"] == cooked["bytes"]
                && receipt["index_blake3_256"] == pin
                && receipt["bytes"] == index["bytes"]
                && receipt["inputs"] == end["position"]["boundary"],
            "Wrong input directory"
        );
        let read = run(&["input", name, "inputs.tvspan", pin, &at.to_string()])?;
        let observed = self.inspect(at + 1)?;
        let n = read["range"]["bytes"]
            .as_u64()
            .context("Missing page length")?;
        ensure!(
            read["whole_product_verified"] == false
                && read["indexed_product_blake3_256"] == id
                && read["position"] == at
                && observed["transition"]["index"] == at
                && !read["input"].is_null()
                && read["input"] == observed["transition"]["input"]
                && n > 0
                && n < cooked["bytes"].as_u64().context("Missing product length")?,
            "Selected page differs from replay at {at}"
        );
        Ok(json!({"index":index, "product":cooked, "position":at, "page_bytes":n}))
    }

    fn expedition(&self, end: &Value, stats: &mut Value) -> Result<(Value, Value, Value)> {
        let tool = || self.tools.cmd("taktvale-expedition");
        let player = || self.tools.cmd("taktvale-bellback");
        let game = call(
            tool()
                .current_dir(&self.dir)
                .args(["cook", "mission", "source.json", "journey.tvx"]),
            None,
            0,
        )?;
        let view = call(
            player()
                .current_dir(&self.dir)
                .args(["scene", "cook", "view.json", "scene.tvv"]),
            None,
            0,
        )?;
        let id = digest(&game["file_blake3_256"])?;
        let vid = digest(&view["file_blake3_256"])?;
        let common = product(&self.dir, "journey.tvx")?;
        let display = product(&self.dir, "scene.tvv")?;
        ensure!(
            common["blake3"] == id
                && display["blake3"] == vid
                && game["bytes"] == common["bytes"]
                && view["bytes"] == display["bytes"]
                && view["format"] == "TVVIEW01",
            "Cook receipt mismatch"
        );
        let check = call(
            tool().current_dir(&self.dir).args([
                "check",
                "mission",
                "source.json",
                "journey.tvx",
                id,
            ]),
            None,
            0,
        )?;
        ensure!(check["matches"] == true, "Edited mission differs from cook");
        let stale = call(
            tool()
                .current_dir(&self.dir)
                .args(["run", "journey.tvx", &"0".repeat(64)]),
            None,
            2,
        )?;
        ensure!(
            stale["error"] == "product_digest",
            "Expected a product identity rejection"
        );
        let run = call(
            tool()
                .current_dir(&self.dir)
                .args(["run", "journey.tvx", id]),
            None,
            0,
        )?;
        let mut cooked = player();
        cooked.current_dir(&self.dir).args([
            "--cooked",
            "journey.tvx",
            id,
            "--view",
            "scene.tvv",
            vid,
        ]);
        let mut editable = player();
        editable.current_dir(&self.dir).args([
            "--cooked",
            "journey.tvx",
            id,
            "--scene",
            "view.json",
        ]);
        let start = Instant::now();
        let plan = call(cooked.arg("plan"), None, 0)?;
        stats["player_query_ms"] = json!(ms(start));
        ensure!(
            plan == call(editable.arg("plan"), None, 0)?,
            "Different editable playback plan"
        );
        let take = &plan["take"];
        for state in [&game, &run, take] {
            ensure!(
                state["mission"] == end["content"]
                    && state["state"] == end["state"]
                    && state["trace"] == end["trace"],
                "Expedition product differs from replay"
            );
        }
        ensure!(
            take["expedition_end"] == end["position"]["boundary"]
                && take["stage"] == "won"
                && take["boundaries"]["entry"] == 901
                && take["boundaries"]["route"]["returned"] == 3252
                && plan["shots"]
                    .as_array()
                    .is_some_and(|s| !s.is_empty() && s.iter().all(|x| x["status"] == "ready")),
            "Expedition shots or transitions changed"
        );
        let shot = call(
            player().current_dir(&self.dir).args([
                "--cooked",
                "journey.tvx",
                id,
                "--view",
                "scene.tvv",
                vid,
                "inspect",
                "trailhead",
            ]),
            None,
            0,
        )?;
        let initial = self.inspect(0)?;
        ensure!(
            shot["boundary"] == 0
                && shot["state"] == initial["state"]
                && shot["trace"] == initial["trace"]
                && shot["scene"]["shots"][0]["camera"]["azimuth"].as_f64()
                    == self.inputs["view"]["shots"][0]["camera"]["azimuth"].as_f64(),
            "Wrong departure"
        );
        Ok((common, display, shot["camera"].clone()))
    }

    fn settlement(&self, end: &Value, stats: &mut Value) -> Result<(Value, Value, Value)> {
        let plan = call(
            self.tools
                .cmd("taktvale-alder")
                .current_dir(&self.dir)
                .args(["plan", "--brief", "source.json"]),
            None,
            0,
        )?;
        let compiled = compose(self.tools, &self.inputs["source"])?;
        ensure!(
            plan == compiled
                && plan["map"] == self.inputs["source"]["map"]
                && plan["inputs"]
                    .as_array()
                    .is_some_and(|v| end["position"]["boundary"] == v.len()),
            "Settlement plans differ"
        );
        save(&self.dir.join("common.json"), &plan)?;
        let start = Instant::now();
        let report = call(
            self.tools
                .cmd("taktvale-alder")
                .current_dir(&self.dir)
                .args(["cameras", "end", "view.json", "--brief", "source.json"]),
            None,
            0,
        )?;
        ensure!(
            report["world"] == end["view"]
                && report["world"]["state"] == end["state"]
                && report["cursor"] == end["position"]["boundary"],
            "Wrong settlement world"
        );
        stats["player_query_ms"] = json!(ms(start));
        Ok((
            product(&self.dir, "common.json")?,
            product(&self.dir, "view.json")?,
            report["cameras"]["shot-fireside"].clone(),
        ))
    }
}

pub(super) fn check_camera(game: Game, view: &Value, camera: &Value) -> Result<()> {
    let shot = &view["shots"][0];
    let fov = match game {
        Emberford => {
            let angle = shot["camera"]["azimuth"]
                .as_f64()
                .context("No azimuth")?
                .to_radians();
            let right = &camera["right"];
            ensure!(
                (right[0].as_f64().context("Missing right X")? - angle.cos()).abs() < 1e-5
                    && (right[2].as_f64().context("Missing right Z")? + angle.sin()).abs() < 1e-5,
                "Wrong trailhead orientation"
            );
            &shot["camera"]["fov"]
        }
        Alder => &shot["fov_y"],
    };
    let focal = 1.0 / (fov.as_f64().context("Missing FOV")?.to_radians() * 0.5).tan();
    ensure!(
        camera["eye"]
            .as_array()
            .is_some_and(|a| a.len() == 3 && a.iter().all(Value::is_number))
            && (camera["focal"].as_f64().context("Missing focal length")? - focal).abs() < 1e-5,
        "Wrong resolved camera"
    );
    Ok(())
}

pub fn compose(tools: &Tools, brief: &Value) -> Result<Value> {
    let value = call(
        tools
            .cmd("taktvale")
            .args(["--read-only", "camp", "compose"]),
        Some(brief),
        0,
    )?;
    ensure!(
        value["status"] == "ok" && value["plan"]["map"].is_object(),
        "Brief did not compile"
    );
    Ok(value["plan"].clone())
}

fn product(root: &Path, name: &str) -> Result<Value> {
    let bytes = fs::read(root.join(name))?;
    ensure!(!bytes.is_empty(), "Empty {name}");
    Ok(json!({"file":name,"bytes":bytes.len(),"blake3":blake3::hash(&bytes).to_hex().as_str()}))
}
