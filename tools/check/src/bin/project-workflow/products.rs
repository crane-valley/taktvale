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
        } = self.settlement(end, stats)?;
        let mut evidence = json!({"common":common,"display":display});
        if let Some(project) = self.project {
            if change.view() {
                project.check_cameras(view, &camera, |index, control| {
                    self.control_camera(index, control)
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

    fn control_camera(&self, index: usize, view: &Value) -> Result<Value> {
        let temporary = tempfile::tempdir_in(&self.dir)?;
        let path = temporary.path().join("view.json");
        save(&path, view)?;
        let shot = &view["shots"][index];
        let result = self.settlement_cameras(&path)?;
        let camera = result["cameras"][format!("shot-{}", string(&shot["name"])?)].clone();
        temporary.close()?;
        Ok(camera)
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
            check_camera(shot, &camera).with_context(|| format!("Shot {index}"))?;
            if self.project.is_none() {
                return Ok(camera);
            }
            cameras.push(camera);
        }
        Ok(Value::Array(cameras))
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
                Barrier {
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

pub(super) fn check_camera(shot: &Value, camera: &Value) -> Result<()> {
    let fov = &shot["fov_y"];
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
