//! Declarative, guarded replacements on fresh copies of the public projects.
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
            serde_json::from_slice::<Value>(&bytes)? == json!(batch),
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
        if let Some(expected) = &self.expect {
            ensure!(
                self.change().source(),
                "Expect a replay difference only for a source edit"
            );
            ensure!(
                matches!(expected.kind.as_str(), "input" | "events" | "state")
                    && (expected.path.is_empty() || expected.path.starts_with('/')),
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
            ensure!(*field == edit.from, "Baseline changed at {path}");
            *field = edit.to.clone();
        }
        Ok(next)
    }

    pub fn change(&self) -> Change {
        let touches = |prefix: &str| self.changes.iter().any(|c| c.path.starts_with(prefix));
        Change::Edited {
            source: touches("/source/"),
            view: touches("/view/"),
        }
    }

    pub fn check_cameras(
        &self,
        view: &Value,
        actual: &Value,
        mut resolve: impl FnMut(usize, &Value) -> Result<Value>,
    ) -> Result<()> {
        for edit in &self.changes {
            if let Some(path) = edit.path.strip_prefix("/view/shots/") {
                let (index, field) = path.split_once('/').context("Expected a shot field")?;
                let index = index.parse::<usize>()?;
                if matches!(
                    field.split('/').next(),
                    Some("camera" | "eye" | "target" | "fov_y" | "roll")
                ) {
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
        }
        Ok(())
    }

    pub fn check_difference(&self, first: &Value) -> Result<()> {
        if let Some(expected) = &self.expect {
            ensure!(
                first["boundary"] == expected.boundary
                    && first["kind"] == expected.kind
                    && first["path"] == expected.path,
                "Unexpected first difference at boundary {} ({}, {})",
                first["boundary"],
                first["kind"],
                first["path"]
            );
        }
        Ok(())
    }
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

pub fn summary(spec: &Batch, report: &Value) -> Result<Value> {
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
            json!({"archive":zip,"sha256":receipt["sha256"],"changed_files":package["changed_files"]})
        } else {
            Value::Null
        };
        let edited = &report["games"][game][1];
        results[game] = json!({
            "paths":project.changes.iter().map(|c| &c.path).collect::<Vec<_>>(),
            "first_difference":edited["evidence"]["diagnosis"]["first_difference"],
            "changed_products":edited["changed_products"], "changed_cameras":changed_cameras,
            "changed_files":edit["changed_files"], "kit":kit,
            "undo":{"changed_files":undo["changed_files"], "kit_changed_files":undo["package"]["changed_files"]}
        });
    }
    Ok(results)
}
