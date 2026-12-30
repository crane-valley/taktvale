//! Declarative, guarded replacements on fresh copies of the public projects.
#[path = "../../../../../action/src/mcp/message.rs"]
mod message;
use super::*;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io::Read};

const MAX_BYTES: u64 = 64 * 1024;
const MAX_CHANGES: usize = 64;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    version: u32,
    pub projects: Vec<Project>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub game: Game,
    changes: Vec<Replacement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expect: Option<Expected>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expect_event: Option<Expected>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    path: String,
    from: Value,
    to: Value,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Expected {
    boundary: u64,
    kind: String,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    observed: Option<Value>,
}

impl Expected {
    fn check(&self, first: &Value) -> Result<()> {
        ensure!(
            first["boundary"] == self.boundary
                && first["kind"] == self.kind
                && first["path"] == self.path
                && self
                    .expected
                    .as_ref()
                    .is_none_or(|v| first.get("expected") == Some(v))
                && self
                    .observed
                    .as_ref()
                    .is_none_or(|v| first.get("observed") == Some(v)),
            "Unexpected {} difference at boundary {} ({})",
            self.kind,
            first["boundary"],
            first["path"]
        );
        Ok(())
    }
}

impl Replacement {
    fn source(&self) -> bool {
        self.path == "/source" || self.path.starts_with("/source/")
    }

    fn camera(&self) -> Option<(&str, &str)> {
        let path = self.path.strip_prefix("/view/shots/")?;
        let (index, field) = path.split_once('/')?;
        matches!(
            field.split('/').next(),
            Some("camera" | "eye" | "target" | "fov_y" | "roll")
        )
        .then_some((index, path))
    }
}

impl Batch {
    pub fn read(path: &Path) -> Result<Self> {
        ensure!(path.is_file(), "Expected a regular edit file");
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= MAX_BYTES,
            "Edit file exceeds {MAX_BYTES} bytes"
        );
        let batch: Self = serde_json::from_slice(&bytes).context("Read workflow edits")?;
        // Serde also accepts positional structs and null in optional fields.
        ensure!(
            serde_json::from_slice::<message::Unique>(&bytes)?.0 == json!(batch),
            "Use named edit fields and omit unused expectations"
        );
        ensure!(batch.version == 1, "Expected edit version 1");
        ensure!(
            (1..=2).contains(&batch.projects.len()),
            "Select one or two projects"
        );
        let mut games = BTreeSet::new();
        for project in &batch.projects {
            ensure!(games.insert(project.game.name()), "Duplicate project");
            project.validate().with_context(|| project.game.name())?;
        }
        Ok(batch)
    }
}

impl Project {
    fn validate(&self) -> Result<()> {
        ensure!(
            (1..=MAX_CHANGES).contains(&self.changes.len()),
            "Expected 1 to {MAX_CHANGES} replacements"
        );
        let mut seen = BTreeSet::new();
        for (index, edit) in self.changes.iter().enumerate() {
            let path = &edit.path;
            if path == "/source" {
                ensure!(
                    self.changes.iter().filter(|c| c.source()).count() == 1,
                    "A complete source cannot be combined with other source edits"
                );
                ensure!(
                    edit.from.is_object() && edit.to.is_object() && edit.from != edit.to,
                    "Provide two different complete source objects"
                );
                continue;
            }
            ensure!(
                path.starts_with("/source/") || path.starts_with("/view/"),
                "Change {index} must target /source/ or /view/"
            );
            ensure!(
                path[1..].split('/').all(|key| !key.is_empty()
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')),
                "Invalid field path at change {index}"
            );
            ensure!(seen.insert(path), "Repeated edit at {path}");
            let (a, b) = (&edit.from, &edit.to);
            let distinct_numbers = a.is_number()
                && b.is_number()
                && ((!a.is_f64() && !b.is_f64()) || a.as_f64() != b.as_f64());
            ensure!(
                a != b
                    && (distinct_numbers
                        || (a.is_boolean() && b.is_boolean())
                        || (a.is_string() && b.is_string())),
                "Replace a scalar with a different value of the same type at {path}"
            );
        }
        if let Some(event) = &self.expect_event {
            ensure!(event.kind == "events", "Expected an ordered event");
        }
        for expected in self.expect.iter().chain(&self.expect_event) {
            ensure!(
                self.change().source(),
                "Expect a replay difference only for a source edit"
            );
            ensure!(
                matches!(expected.kind.as_str(), "input" | "events" | "state")
                    && (expected.kind == "state" || expected.boundary > 0)
                    && (expected.path.is_empty() || expected.path.starts_with('/'))
                    && expected.expected.is_some() == expected.observed.is_some()
                    && (expected.expected.is_none() || expected.expected != expected.observed),
                "Invalid replay expectation"
            );
        }
        Ok(())
    }

    pub fn apply(&self, base: &Value) -> Result<Value> {
        let mut next = base.clone();
        for edit in &self.changes {
            let path = &edit.path;
            let field = next
                .pointer_mut(path)
                .with_context(|| format!("Missing baseline field {path}"))?;
            let expand = |mut value: Value| {
                if path == "/source" && matches!(self.game, Alder) && value.get("map").is_none() {
                    value["map"] = base["source"]["map"].clone();
                }
                value
            };
            ensure!(
                *field == expand(edit.from.clone()),
                "Baseline changed at {path}"
            );
            let replacement = expand(edit.to.clone());
            ensure!(*field != replacement, "No change at {path}");
            *field = replacement;
        }
        Ok(next)
    }

    pub fn change(&self) -> Change {
        Change::Edited {
            source: self.changes.iter().any(Replacement::source),
            view: self.changes.iter().any(|c| c.path.starts_with("/view/")),
        }
    }

    pub fn check_cameras(
        &self,
        view: &Value,
        actual: &Value,
        mut resolve: impl FnMut(usize, &Value) -> Result<Value>,
    ) -> Result<()> {
        for edit in &self.changes {
            if let Some((index, path)) = edit.camera() {
                let index = index.parse::<usize>()?;
                // Keep other edits in place so a changed target or lens cannot hide a no-op.
                let mut control = view.clone();
                *control
                    .pointer_mut(&format!("/shots/{path}"))
                    .context("Missing shot field")? = edit.from.clone();
                let camera =
                    resolve(index, &control).with_context(|| format!("Check {}", edit.path))?;
                ensure!(
                    actual[index].is_object() && camera.is_object() && camera != actual[index],
                    "Camera edit had no effect at {}",
                    edit.path
                );
            }
        }
        Ok(())
    }

    pub fn check_difference(&self, comparison: &Value) -> Result<()> {
        if let Some(expected) = &self.expect {
            expected.check(&comparison["first_difference"])?;
        }
        if let Some(event) = &self.expect_event {
            event.check(&comparison["first_event_difference"])?;
        }
        Ok(())
    }

    pub fn check_sources(
        &self,
        inputs: &Value,
        combined: &Value,
        mut replay: impl FnMut(&Value) -> Result<Value>,
    ) -> Result<Value> {
        let mut evidence = json!({});
        let count = self.changes.iter().filter(|c| c.source()).count();
        for edit in self.changes.iter().filter(|c| c.source()) {
            let control_result;
            let proof = if count == 1 {
                combined
            } else {
                let mut control = inputs.clone();
                *control
                    .pointer_mut(&edit.path)
                    .context("Missing source field")? = edit.from.clone();
                control_result = replay(&control["source"]).with_context(|| {
                    format!("Check {} in isolation. If these edits depend on each other, replace the whole /source object.", edit.path)
                })?;
                &control_result
            };
            let diff = &proof["comparison"];
            let effect = [
                "first_input_difference",
                "first_event_difference",
                "first_state_difference",
            ]
            .into_iter()
            .map(|key| &diff[key])
            .filter(|change| {
                // A longer unused tick budget can change the initial wildlife digest.
                // A map digest can likewise change without any new action.
                change.is_object()
                    && !(change["kind"] == "state"
                        && matches!(
                            change["path"].as_str(),
                            Some("/map" | "/wildlife" | "/state" | "")
                        ))
            })
            .min_by_key(|change| change["boundary"].as_u64());
            let ends = [
                &proof["expected"]["position"],
                &proof["observed"]["position"],
            ];
            let length_changed = ends.iter().all(|p| p["at_end"] == true)
                && ends[0]["boundary"] != ends[1]["boundary"];
            let visible = visible_field_at_end(proof);
            ensure!(
                effect.is_some() || length_changed || visible.is_some(),
                "Source edit had no replay effect at {}",
                edit.path
            );
            evidence[&edit.path] = json!({"effect":"replay_changed","first":effect,
                "visible_field_at_end":visible,
                "expected_end":ends[0]["boundary"],"observed_end":ends[1]["boundary"]});
        }
        Ok(evidence)
    }
}

fn visible_field_at_end(proof: &Value) -> Option<&str> {
    // The first state difference can be a digest even when other fields change.
    let left = proof["expected"]["view"].as_object()?;
    let right = proof["observed"]["view"].as_object()?;
    left.keys()
        .chain(right.keys())
        .map(String::as_str)
        .find(|&key| {
            !matches!(key, "map" | "wildlife" | "state") && left.get(key) != right.get(key)
        })
}

pub fn differences(originals: &Files, files: &Files, change: Change) -> Result<Value> {
    let changed: BTreeSet<_> = originals
        .keys()
        .chain(files.keys())
        .filter(|path| originals.get(*path) != files.get(*path))
        .collect();
    if change == Change::Undo {
        ensure!(changed.is_empty(), "Undo changed files: {changed:?}");
    }
    Ok(json!(changed))
}

pub fn summary(spec: &Batch, report: &Value, scratch: &Path) -> Result<Value> {
    let mut results = json!({});
    for project in &spec.projects {
        let game = project.game.name();
        let measurements = &report["measurements"][game];
        let edit = &measurements[1]["measurements"];
        let undo = &measurements[2]["measurements"];
        let installed = report["scope"] == "kits";
        ensure!(
            undo["changed_files"] == json!([])
                && (!installed || undo["package"]["changed_files"] == json!([])),
            "Undo not verified"
        );
        let original = &measurements[0]["measurements"]["resolved_cameras"];
        let cameras = edit["resolved_cameras"]
            .as_array()
            .context("Missing cameras")?;
        ensure!(
            original
                .as_array()
                .is_some_and(|a| a.len() == cameras.len())
                && undo["resolved_cameras"] == *original,
            "Camera inventory changed across undo"
        );
        let changed_cameras: Vec<_> = (0..cameras.len())
            .filter(|&i| original[i] != cameras[i])
            .collect();
        let package = &edit["package"];
        let kit = if installed {
            let receipt = &package["result"];
            let zip = Path::new(string(&receipt["directory"])?)
                .join("dist")
                .join(string(&receipt["archive"])?);
            let zip = zip.canonicalize()?;
            let relative = zip
                .strip_prefix(scratch.canonicalize()?)
                .context("ZIP outside the build root")?;
            json!({"archive":relative,"relative_to":"artifact_root","sha256":receipt["sha256"],"changed_files":package["changed_files"]})
        } else {
            Value::Null
        };
        let edited = &report["games"][game][1];
        let diagnosis = &edited["evidence"]["diagnosis"];
        let mut effects = json!({});
        for edit in &project.changes {
            effects[&edit.path] = if edit.source() {
                diagnosis["controls"]
                    .get(&edit.path)
                    .context("Missing source control")?
                    .clone()
            } else if edit.camera().is_some() {
                json!({"effect":"camera_changed"})
            } else {
                json!({"effect":"unchecked"})
            };
        }
        results[game] = json!({
            "paths":project.changes.iter().map(|c| &c.path).collect::<Vec<_>>(),
            "effects":effects,
            "first_difference":diagnosis["first_difference"],
            "first_input_difference":diagnosis["first_input_difference"],
            "first_event_difference":diagnosis["first_event_difference"],
            "first_state_difference":diagnosis["first_state_difference"],
            "first_placement_difference":diagnosis["first_placement_difference"],
            "unavailable":diagnosis["unavailable"],
            "changed_products":edited["changed_products"], "changed_cameras":changed_cameras,
            "changed_files":edit["changed_files"], "kit":kit,
            "undo":{"changed_files":undo["changed_files"], "kit_changed_files":undo["package"]["changed_files"]}
        });
    }
    Ok(results)
}
