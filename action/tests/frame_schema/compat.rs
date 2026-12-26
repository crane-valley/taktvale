//! Check the history of fixed layouts independently of Rust's generated spelling.
use super::generate;
use serde_json::Value;
use std::collections::BTreeMap;

pub const PUBLISHED: &str = include_str!("published/frames.json");

#[derive(Default)]
struct Ledger<'a> {
    numbers: BTreeMap<u64, (&'a str, &'a str, usize)>,
    names: BTreeMap<&'a str, u64>,
}

impl<'a> Ledger<'a> {
    // A gap in the sequence of *declared* layouts retires the symbol forever.
    fn record(
        &mut self,
        index: usize,
        number: u64,
        name: &'a str,
        kind: &'a str,
    ) -> Result<(), String> {
        if let Some((old, ty, last)) = self.numbers.insert(number, (name, kind, index)) {
            if last + 1 != index {
                return Err(format!("retired {old} ({number}) cannot return as {name}"));
            }
            if old != name || ty != kind {
                return Err(format!(
                    "cannot change {old} ({number}, {ty}) to {name} ({kind})"
                ));
            }
        }
        if let Some(old) = self.names.insert(name, number)
            && old != number
        {
            return Err(format!("cannot renumber {name} from {old} to {number}"));
        }
        Ok(())
    }
}

fn history(versions: &[Value]) -> Result<(), String> {
    let mut fields = Ledger::default();
    let mut tags = BTreeMap::<u64, Ledger>::new();
    for (index, frame) in versions.iter().enumerate() {
        let path = format!("{} v{}", frame["name"].as_str().unwrap(), frame["version"]);
        for field in frame["fields"].as_array().unwrap() {
            let id = field["id"].as_u64().unwrap();
            let name = field["name"].as_str().unwrap();
            let kind = &field["type"];
            let encoding = match kind {
                Value::String(s) => s.as_str(),
                _ if kind["enum8"].is_array() => "enum8",
                _ => return Err(format!("{path}.{name} has an unsupported representation")),
            };
            fields
                .record(index, id, name, encoding)
                .map_err(|e| format!("{path}.{name} field {e}"))?;
            if let Some(variants) = kind["enum8"].as_array() {
                for tag in variants {
                    let key = tag["value"].as_u64().unwrap();
                    let label = tag["name"].as_str().unwrap();
                    tags.entry(id)
                        .or_default()
                        .record(index, key, label, "tag")
                        .map_err(|e| format!("{path}.{name} tag {e}"))?;
                }
            }
        }
    }
    Ok(())
}

fn checked(text: &str) -> Result<Vec<Value>, String> {
    // Only inspect the bounded, fully validated vocabulary of the real compiler.
    generate(text)?;
    let mut value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    // Serde can also decode structs from positional arrays. Only named records
    // have the keys used below, including those in the version history.
    let Some(Value::Array(mut frames)) = value.get_mut("frames").map(Value::take) else {
        return Err("expected a named schema".into());
    };
    for frame in &mut frames {
        let fields = frame
            .get_mut("fields")
            .and_then(Value::as_array_mut)
            .ok_or("expected a named frame")?;
        for field in &mut *fields {
            if !field.is_object() {
                return Err("expected a named field".into());
            }
            if let Some(tags) = field["type"].get_mut("enum8").and_then(Value::as_array_mut) {
                if tags.iter().any(|tag| !tag.is_object()) {
                    return Err("expected named tags".into());
                }
                tags.sort_by_key(|tag| tag["value"].as_u64().unwrap());
            }
        }
        fields.sort_by_key(|f| f["offset"].as_u64().unwrap());
    }
    frames.sort_by(|a, b| {
        a["name"]
            .as_str()
            .cmp(&b["name"].as_str())
            .then_with(|| a["version"].as_u64().cmp(&b["version"].as_u64()))
    });
    for family in frames.chunk_by(|a, b| a["name"] == b["name"]) {
        history(family)?;
    }
    Ok(frames)
}

/// Return the number of distinct new layouts, never permission to exchange them.
pub fn compare(published: &str, candidate: &str) -> Result<usize, String> {
    let old = checked(published).map_err(|e| format!("published schema: {e}"))?;
    let new = checked(candidate).map_err(|e| format!("candidate schema: {e}"))?;
    for frame in &old {
        let name = frame["name"].as_str().unwrap();
        let version = frame["version"].as_u64().unwrap();
        let Some(next) = new
            .iter()
            .find(|f| f["name"] == name && f["version"] == version)
        else {
            return Err(format!("missing published {name} v{version}"));
        };
        if next != frame {
            let before = frame["fields"].as_array().unwrap();
            let after = next["fields"].as_array().unwrap();
            let mismatch = before
                .iter()
                .zip(after)
                .position(|(a, b)| a != b)
                .unwrap_or(before.len().min(after.len()));
            return Err(format!(
                "{name} v{version} changed at field {}. Expected {} ({} B), got {} ({} B). Keep this layout and add a new version",
                mismatch + 1,
                frame["fields"][mismatch],
                frame["bytes"],
                next["fields"][mismatch],
                next["bytes"]
            ));
        }
    }
    for frame in &new {
        let name = frame["name"].as_str().unwrap();
        let version = frame["version"].as_u64().unwrap();
        if old
            .iter()
            .any(|f| f["name"] == name && f["version"].as_u64().unwrap() > version)
            && !old.contains(frame)
        {
            return Err(format!(
                "cannot insert {name} v{version} before a published version"
            ));
        }
    }
    Ok(new.len() - old.len())
}
