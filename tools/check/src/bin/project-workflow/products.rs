//! Compare the actual common and display products with the editable inputs.
use super::*;
use recovery::Barrier;

struct Products {
    common: Value,
    display: Value,
    camera: Value,
    barrier: Barrier,
}

impl Case<'_> {
    pub fn products(
        &self,
        end: &Value,
        diagnosis: &Value,
        stats: &mut Value,
        change: Change,
    ) -> Result<(Value, Barrier)> {
        let source = &self.inputs["source"];
        let view = &self.inputs["view"];
        save(&self.dir.join("source.json"), source)?;
        save(&self.dir.join("view.json"), view)?;
        let Products {
            common,
            display,
            camera,
            barrier,
        } = match self.game {
            Emberford => {
                save(&self.dir.join("common.json"), source)?;
                self.expedition(end, stats)?
            }
            Alder => self.settlement(end, stats)?,
        };
        stats["range"] = self.range(&common, end, diagnosis)?;
        let mut evidence = json!({"common":common,"display":display});
        if let Some(project) = self.project {
            if change.view() {
                project.check_cameras(view, &camera, |index, control| {
                    self.control_camera(&common, index, control)
                })?;
            }
            // Keep raw floating-point results for exact local undo outside the cross-host digest.
            save(&self.dir.join("cameras.json"), &camera)?;
            evidence["shots_checked"] = json!(camera.as_array().context("Missing cameras")?.len());
            stats["resolved_cameras"] = camera;
        } else {
            evidence["camera"] = camera;
        }
        Ok((evidence, barrier))
    }

    fn control_camera(&self, common: &Value, index: usize, view: &Value) -> Result<Value> {
        let temporary = tempfile::tempdir_in(&self.dir)?;
        let path = temporary.path().join("view.json");
        save(&path, view)?;
        let shot = &view["shots"][index];
        let camera = match self.game {
            Emberford => {
                let cooked = temporary.path().join("scene.tvv");
                let receipt = call(
                    self.tools
                        .cmd("taktvale-bellback")
                        .current_dir(&self.dir)
                        .args(["scene", "cook"])
                        .arg(&path)
                        .arg(&cooked),
                    None,
                    0,
                )?;
                self.expedition_shot(
                    digest(&common["blake3"])?,
                    &cooked,
                    digest(&receipt["file_blake3_256"])?,
                    string(&shot["id"])?,
                )?["camera"]
                    .clone()
            }
            Alder => {
                let result = self.settlement_cameras(&path)?;
                result["cameras"][format!("shot-{}", string(&shot["name"])?)].clone()
            }
        };
        temporary.close()?;
        Ok(camera)
    }

    fn expedition_shot(&self, id: &str, path: &Path, vid: &str, name: &str) -> Result<Value> {
        call(
            self.tools
                .cmd("taktvale-bellback")
                .current_dir(&self.dir)
                .args(["--cooked", "journey.tvx", id, "--view"])
                .arg(path)
                .args([vid, "inspect", name]),
            None,
            0,
        )
    }

    fn settlement_cameras(&self, path: &Path) -> Result<Value> {
        call(
            self.tools
                .cmd("taktvale-alder")
                .current_dir(&self.dir)
                .args(["cameras", "end"])
                .arg(path)
                .args(["--brief", "source.json"]),
            None,
            0,
        )
    }

    fn cameras(&self, mut resolve: impl FnMut(usize, &Value) -> Result<Value>) -> Result<Value> {
        let shots = self.inputs["view"]["shots"]
            .as_array()
            .filter(|s| !s.is_empty())
            .context("Missing shots")?;
        let mut cameras = Vec::new();
        for (index, shot) in shots.iter().enumerate() {
            let camera = resolve(index, shot)?;
            check_camera(self.game, shot, &camera).with_context(|| format!("Shot {index}"))?;
            if self.project.is_none() {
                return Ok(camera);
            }
            cameras.push(camera);
        }
        Ok(Value::Array(cameras))
    }

    fn range(&self, common: &Value, end: &Value, diagnosis: &Value) -> Result<Value> {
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
        let at = if self.project.is_some() {
            [
                "first_input_difference",
                "first_event_difference",
                "first_state_difference",
            ]
            .into_iter()
            .filter_map(|name| diagnosis[name]["input_index"].as_u64())
            .min()
            .or_else(|| diagnosis["through"].as_u64().map(|n| n.saturating_sub(1)))
            .unwrap_or(0)
        } else {
            at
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

    fn expedition(&self, end: &Value, stats: &mut Value) -> Result<Products> {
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
        let entry = take["boundaries"]["entry"]
            .as_u64()
            .context("Missing entry")?;
        let returned = take["boundaries"]["route"]["returned"]
            .as_u64()
            .context("Missing return")?;
        let finish = end["position"]["boundary"]
            .as_u64()
            .context("Missing end")?;
        ensure!(
            take["expedition_end"] == finish
                && take["stage"] == "won"
                && 1 < entry
                && entry < returned
                && returned <= finish
                && (self.project.is_some() || (entry, returned) == (901, 3252))
                && plan["shots"]
                    .as_array()
                    .is_some_and(|s| !s.is_empty() && s.iter().all(|x| x["status"] == "ready")),
            "Expedition shots or transitions changed"
        );
        let cameras = self.cameras(|index, source| {
            let name = string(&source["id"])?;
            let shot = self.expedition_shot(id, Path::new("scene.tvv"), vid, name)?;
            let boundary = shot["boundary"].as_u64().context("Missing shot boundary")?;
            let observed = self.inspect(boundary)?;
            let planned = &plan["shots"][index];
            ensure!(
                (self.project.is_some() || (name == "trailhead" && boundary == 0))
                    && planned["id"] == name
                    && planned["boundary"] == boundary
                    && shot["state"] == observed["state"]
                    && shot["trace"] == observed["trace"]
                    && shot["scene"]["shots"][index]["camera"]["azimuth"]
                        .as_f64()
                        .map(|v| v as f32)
                        == source["camera"]["azimuth"].as_f64().map(|v| v as f32),
                "Wrong shot {name}"
            );
            Ok(shot["camera"].clone())
        })?;
        Ok(Products {
            common,
            display,
            camera: cameras,
            barrier: Barrier::Encounter(entry),
        })
    }

    fn settlement(&self, end: &Value, stats: &mut Value) -> Result<Products> {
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
        let report = self.settlement_cameras(Path::new("view.json"))?;
        ensure!(
            report["world"] == end["view"]
                && report["world"]["state"] == end["state"]
                && report["cursor"] == end["position"]["boundary"],
            "Wrong settlement world"
        );
        stats["player_query_ms"] = json!(ms(start));
        Ok(Products {
            common: product(&self.dir, "common.json")?,
            display: product(&self.dir, "view.json")?,
            barrier: if self.project.is_some() {
                recovery::delivery(&plan)?
            } else {
                Barrier::Delivery {
                    at: 37,
                    key: json!([2, 1, 12]),
                }
            },
            camera: self.cameras(|_, shot| {
                let name = string(&shot["name"])?;
                ensure!(
                    self.project.is_some() || name == "fireside",
                    "Missing fireside"
                );
                Ok(report["cameras"][format!("shot-{name}")].clone())
            })?,
        })
    }
}

pub(super) fn check_camera(game: Game, shot: &Value, camera: &Value) -> Result<()> {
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
                "Wrong shot orientation"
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
