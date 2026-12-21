use super::*;

pub(crate) fn changes(before: &Value, after: &Value, path: &str, out: &mut Vec<Value>) {
    if before == after {
        return;
    }
    match (before, after) {
        (Value::Object(left), Value::Object(right)) => {
            let keys = left
                .keys()
                .chain(right.keys())
                .collect::<std::collections::BTreeSet<_>>();
            for k in keys {
                let name = k.replace('~', "~0").replace('/', "~1");
                changes(&before[k], &after[k], &format!("{path}/{name}"), out);
            }
        }
        (Value::Array(left), Value::Array(right)) if left.len() == right.len() => {
            for (i, (a, b)) in left.iter().zip(right).enumerate() {
                changes(a, b, &format!("{path}/{i}"), out);
            }
        }
        _ => out.push(json!({"path":path,"before":before,"after":after})),
    }
}

impl Bundle {
    pub(crate) fn diff(&self, next: &Self) -> Result<Value> {
        let mut rows = vec![];
        let after = next.sources();
        for (name, before) in self.sources() {
            changes(
                &serde_json::from_str(&before)?,
                &serde_json::from_str(&after[name])?,
                &format!("/{name}"),
                &mut rows,
            );
        }
        let stone = |p: &Self| p.boulder.as_ref().map_or(Value::Null, Boulder::record);
        if stone(self) != stone(next) {
            rows.push(json!({"path":"/boulder.obj","before":stone(self),"after":stone(next)}));
        }
        Ok(json!({"changes":rows}))
    }
    pub(super) fn edit(&self, path: &str, raw: &str) -> Result<Self> {
        ensure!(
            path.len() <= 256 && raw.len() <= 2048,
            "Use a short field path and at most 2048 bytes of JSON"
        );
        let (key, _) = path
            .strip_prefix('/')
            .and_then(|s| s.split_once('/'))
            .context("Use /FILE/FIELD")?;
        let mut parts = self.sources();
        let text = parts
            .get_mut(key)
            .context("Choose look, wind, trees, cover or effects")?;
        let mut value: Value = serde_json::from_str(text)?;
        let slot = value
            .pointer_mut(&path[key.len() + 1..])
            .context("Unknown field or array element")?;
        let replacement: Value = serde_json::from_str(raw).context("Use a JSON value")?;
        ensure!(
            !slot.is_object() && !replacement.is_object(),
            "Edit a single field or array"
        );
        *slot = replacement;
        *text = serde_json::to_string(&value)?;
        let view = View::read(parts["look"].as_bytes())?;
        let stone = if view.boulder {
            self.boulder.clone()
        } else {
            None
        };
        Self::decode(
            view,
            parts["wind"].as_bytes(),
            parts["cover"].as_bytes(),
            parts["trees"].as_bytes(),
            parts["effects"].as_bytes(),
            stone,
        )
    }
}
