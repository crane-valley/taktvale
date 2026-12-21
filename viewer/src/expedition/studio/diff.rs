//! Studio field paths are made only from fixed schema keys and array indices.
#[cfg(feature = "studio-ui")]
use super::editor::Snapshot;
use super::project::Project;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;

#[cfg(feature = "studio-ui")]
pub struct Review {
    pub before: Snapshot,
    pub edits: usize,
    pub fields: Vec<Change>,
    pub offset: usize,
}
#[derive(Serialize)]
pub struct Change {
    pub path: String,
    pub before: Value,
    pub after: Value,
}

pub fn diff(a: &Project, b: &Project) -> Vec<Change> {
    let mut out = vec![];
    walk(
        &mut out,
        String::new(),
        &serde_json::to_value(a).unwrap(),
        &serde_json::to_value(b).unwrap(),
    );
    out
}

fn walk(out: &mut Vec<Change>, path: String, a: &Value, b: &Value) {
    if a.is_object() || b.is_object() {
        for k in a
            .as_object()
            .into_iter()
            .chain(b.as_object())
            .flat_map(|v| v.keys())
            .collect::<BTreeSet<_>>()
        {
            walk(out, format!("{path}/{k}"), &a[k], &b[k]);
        }
    } else if a.is_array() || b.is_array() {
        let size = |v: &Value| v.as_array().map_or(0, Vec::len);
        for i in 0..size(a).max(size(b)) {
            walk(out, format!("{path}/{i}"), &a[i], &b[i]);
        }
    } else if a != b || (a.is_f64() && a.as_f64().map(f64::to_bits) != b.as_f64().map(f64::to_bits))
    {
        out.push(Change {
            path,
            before: a.clone(),
            after: b.clone(),
        });
    }
}
