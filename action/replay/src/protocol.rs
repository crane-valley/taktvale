use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::Read;

#[derive(Debug, Serialize)]
pub struct Fault {
    pub code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<(usize, usize)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Box<Value>>,
}

impl Fault {
    pub fn input_limit(max_bytes: u64) -> Self {
        Self {
            max_bytes: Some(max_bytes),
            ..Self::new("input_limit")
        }
    }

    pub fn at(code: &'static str, field: &str) -> Self {
        Self {
            field: Some(field.into()),
            ..Self::new(code)
        }
    }

    /// The observed source ends before this boundary.
    pub fn prefix_unavailable(boundary: u32) -> Self {
        Self {
            detail: Some(Box::new(json!({"boundary":boundary,"side":"observed"}))),
            ..Self::new("prefix_unavailable")
        }
    }

    pub fn new(code: &'static str) -> Self {
        Self {
            code,
            tick: None,
            reason: None,
            field: None,
            location: None,
            max_bytes: None,
            detail: None,
        }
    }
}

pub fn read_input(input: impl Read, limit: u64) -> Result<Vec<u8>, Fault> {
    let mut bytes = Vec::new();
    input
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Fault::new("input_read"))?;
    if bytes.len() as u64 > limit {
        return Err(Fault::input_limit(limit));
    }
    Ok(bytes)
}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn segment(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

pub fn mismatch(code: &'static str, submitted: &Value, canonical: &Value) -> Fault {
    let mut path = String::new();
    let (mut left, mut right) = (submitted, canonical);
    loop {
        match (left, right) {
            (Value::Object(a), Value::Object(b)) => {
                let Some(key) = a.keys().chain(b.keys()).find(|k| a.get(*k) != b.get(*k)) else {
                    break;
                };
                path.push('/');
                path.push_str(&segment(key));
                (left, right) = (&left[key], &right[key]);
            }
            (Value::Array(a), Value::Array(b)) => {
                let Some(i) = (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i)) else {
                    break;
                };
                path.push('/');
                path.push_str(&i.to_string());
                (left, right) = (&left[i], &right[i]);
            }
            _ => break,
        }
    }
    if path.is_empty() || path.len() > 512 {
        Fault::new(code)
    } else {
        Fault::at(code, &path)
    }
}

pub fn change(a: &Value, b: &Value, path: &mut String) -> Value {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) if x.keys().eq(y.keys()) => {
            for (k, v) in x {
                if v != &y[k] {
                    path.push('/');
                    path.push_str(&segment(k));
                    return change(v, &y[k], path);
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            for i in 0..x.len().max(y.len()) {
                if x.get(i) != y.get(i) {
                    path.push('/');
                    path.push_str(&i.to_string());
                    return change(&a[i], &b[i], path);
                }
            }
        }
        _ => {}
    }
    json!({"path":path,"expected":a,"observed":b})
}

pub fn decode<T: serde::de::DeserializeOwned + Serialize>(
    bytes: &[u8],
    code: &'static str,
) -> Result<T, Fault> {
    let data: T = serde_json::from_slice(bytes).map_err(|err| Fault {
        location: Some((err.line(), err.column())),
        ..Fault::new(code)
    })?;
    // Reject positional structs and missing nullable fields accepted by Serde.
    let submitted = serde_json::from_slice::<crate::message::Unique>(bytes)
        .map_err(|err| Fault {
            location: Some((err.line(), err.column())),
            ..Fault::new(code)
        })?
        .0;
    let canonical = json!(&data);
    if submitted != canonical {
        return Err(mismatch(code, &submitted, &canonical));
    }
    Ok(data)
}

#[test]
fn nested_free_form_values_cannot_hide_duplicate_keys() {
    let error = decode::<Value>(br#"{"data":{"value":3,"value":4}}"#, "invalid").unwrap_err();
    assert_eq!(error.location.unwrap().0, 1);
    let mismatch = mismatch(
        "invalid",
        &json!({"items":[{"a/b~":null}]}),
        &json!({"items":[{}]}),
    );
    assert_eq!(mismatch.field.as_deref(), Some("/items/0/a~1b~0"));
}

pub fn response(outcome: Result<(u8, Value), Fault>) -> (u8, Value) {
    let (code, mut result) = outcome.unwrap_or_else(|err| {
        let code = match err.code {
            "storage_write" => 1,
            "artifact_exists"
            | "artifact_mismatch"
            | "invalid_artifact_id"
            | "storage_denied"
            | "write_denied"
            | "stale_page"
            | "preview_mismatch"
            | "stale_undo"
            | "revision_conflict"
            | "history_limit" => 4,
            _ => 2,
        };
        (code, json!({"error":err}))
    });
    result["api"] = json!(1);
    result["status"] = json!(match code {
        0 => "ok",
        1 => "error",
        2 => "invalid",
        4 => "refused",
        5 => "incomplete",
        _ => "failed",
    });
    (code, result)
}
